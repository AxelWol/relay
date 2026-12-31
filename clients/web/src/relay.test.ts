import { expect, test, vi } from 'vitest';
import type { Reply, Request } from './worker';

vi.mock('./worker?worker&url', () => ({ default: '/worker.js' }));

/** Keeps the questions until the test answers them. */
const asked: Request[] = [];
let page: ((m: MessageEvent<Reply>) => void) | undefined;
class Silent {
  addEventListener(kind: string, f: typeof page) { if (kind === 'message') page = f; }
  postMessage(r: Request) { asked.push(r); }
}
const answer = async (fn: string, value: unknown) => {
  await vi.waitFor(() => expect(asked[0]?.fn).toBe(fn));
  page?.(new MessageEvent('message', { data: { id: asked.shift()?.id ?? -1, value } }));
};
const folded = (...x: string[]) => ({ server: {}, prefs: { folded: x }, channels: [] });

test('an action is over when its result is on the screen, also if the page was just reading', async () => {
  vi.stubGlobal('Worker', Silent);
  Object.defineProperty(navigator, 'locks', { value: { request: (_: string, __: unknown, run: () => Promise<void>) => run() }, configurable: true });
  const { boot, get, prefer, refresh } = await import('./relay');
  boot();
  await answer('resume', false);
  await vi.waitFor(() => expect(get().phase).toBe('out'));

  const reading = refresh();
  let over = false;
  const change = prefer({ kind: 'fold', group: 'direct', on: true }).then(() => { over = true; });
  // The page asked for this before the change.
  const [snapshot] = asked.splice(0, 1);
  await answer('change_prefs', null);
  page?.(new MessageEvent('message', { data: { id: snapshot?.id ?? -1, value: folded() } }));
  await vi.waitFor(() => expect(asked[0]?.fn).toBe('snapshot'));
  expect(over).toBe(false);
  await answer('snapshot', folded('direct'));
  await Promise.all([reading, change]);
  expect(get().snapshot?.prefs.folded).toEqual(['direct']);
  expect(asked).toEqual([]);
});
