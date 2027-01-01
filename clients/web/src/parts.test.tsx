import { readFileSync } from 'node:fs';
import { fireEvent, render, screen } from '@testing-library/react';
import { expect, test, vi } from 'vitest';
import headers from '../security-headers.json';

vi.mock('./worker?worker&url', () => ({ default: '/worker.js' }));
const { initials, tone } = await import('./Avatar');
const { called, mentions, token } = await import('./Composer');
const { Text } = await import('./Message');
const { address, short } = await import('./People');
const { deviceName, set } = await import('./relay');
const { bytes } = await import('./passkey');
const { Unread } = await import('./Sidebar');
const { Adder } = await import('./ui');

const plain = { style: 'text', bold: false, italic: false } as const;
test('message text is shown as text, never as markup', () => {
  render(<div data-testid="x"><Text blocks={[{ kind: 'text', spans: [{ ...plain, text: '<img src=x onerror=alert(1)>' }, { ...plain, bold: true, italic: true, text: 'fett' }, { ...plain, style: 'link', text: 'https://a.org/?q="><script>' }] }, { kind: 'code', text: '<script>1</script>' }]} /></div>);
  const x = screen.getByTestId('x');
  expect(x.querySelector('img, script')).toBeNull();
  expect(x.textContent).toContain('<img src=x');
  expect(x.querySelector('strong em')?.textContent).toBe('fett');
  const a = screen.getByRole('link');
  expect(a.getAttribute('rel')).toContain('noopener');
  expect(a.textContent).toBe('https://a.org/?q="><script>');
});
test('the form for something new goes away once it is done', () => {
  render(<Adder label="New team">{(close) => <button onClick={close}>Create</button>}</Adder>);
  const button = screen.getByRole('button', { name: 'New team' });
  expect(button.getAttribute('aria-expanded')).toBe('false');
  fireEvent.click(button);
  expect(button.getAttribute('aria-expanded')).toBe('true');
  fireEvent.click(screen.getByRole('button', { name: 'Create' }));
  expect(screen.queryByRole('button', { name: 'Create' })).toBeNull();
  expect(document.activeElement).toBe(button);
  expect(screen.getByRole('status').textContent).toBe('Saved');
  // Opened again, it no longer says so.
  fireEvent.click(button);
  expect(screen.getByRole('status').textContent).toBe('');
});

test('the number of unread messages', () => {
  const at = (n: number, mentions = 0) => { const { container, unmount } = render(<Unread n={n} mentions={mentions} />); const r = [container.querySelector('[aria-hidden]')?.textContent, container.querySelector('.sr')?.textContent]; unmount(); return r; };
  expect(at(0)).toEqual([undefined, undefined]);
  expect(at(1)[0]).toBe('1');
  expect(at(99)[0]).toBe('99');
  // What is seen stays short, what is heard is exact.
  expect(at(100)[0]).toBe('99+');
  expect(at(1234)[1]).toContain('1234');
  expect(at(5, 2)[0]).toBe('@5');
});
test('suggestions while writing', () => {
  for (const w of ['', 'a', 'anna', 'anna.h', 'hub']) expect(called('anna.huber', w)).toBe(true);
  expect(['lüd', 'müller'].map((w) => called('Anna Müller-Lüdenscheidt', w))).toEqual([true, true]);
  expect(['nna', 'b'].map((w) => called('Anna Huber', w))).toEqual([false, false]);
  expect(token('Hallo @an', 9)).toEqual({ sign: '@', word: 'an', from: 6 });
  expect(token('/umf', 4)).toEqual({ sign: '/', word: 'umf', from: 0 });
  expect(token('Gut :dau', 8)).toEqual({ sign: ':', word: 'dau', from: 4 });
  expect(token('um 10:30', 8)).toBeUndefined();
  expect(token('also :d', 7)).toBeUndefined();
  expect(token('a/b', 3)).toBeUndefined();
  expect(token('mail@an', 7)).toBeUndefined();
});
test('addresses and mentions', () => {
  set({ snapshot: { server: { server: 'a.org' } } as never });
  expect(short('@kim:a.org')).toBe('@kim');
  expect(short('@kim:b.org')).toBe('@kim:b.org');
  expect(address('kim', 'a.org')).toBe('@kim:a.org');
  expect(address(' @Kim:B.org ', 'a.org')).toBe('@kim:b.org');
  expect(address('kim meier', 'a.org')).toBeUndefined();
  const m = [{ user: '@kim:a.org' }, { user: '@kim:b.org' }, { user: '@eva:a.org' }];
  expect(mentions('@kim, siehe @kim:b.org. Nicht x@eva', m)).toEqual(['@kim:a.org', '@kim:b.org']);
});
test('names of devices', () => {
  expect(deviceName('Mozilla/5.0 (Windows NT 10.0) AppleWebKit Chrome/140 Safari/537 Edg/140')).toBe('Edge (Windows)');
  expect(deviceName('Mozilla/5.0 (iPhone) AppleWebKit Version/26 Safari/605')).toBe('Safari (iOS)');
});
test('base64url', () => expect([...bytes('-_8')]).toEqual([251, 255]));
test('the page may not load or run anything foreign', () => {
  const csp = headers['Content-Security-Policy'];
  expect(csp).not.toMatch(/unsafe-inline|'unsafe-eval'|https?:|\*/);
  expect(csp).toContain("default-src 'none'");
  expect(readFileSync('index.html', 'utf8')).not.toMatch(/<script(?![^>]*src=)|style=/);
});
test('initials are the same as in the other apps', () => {
  // Same names as in crates/relay-client/src/avatar.rs.
  expect(['Anna Berger', 'anna', 'Dr. Jörg von Öhm', '@kim.lee:b.org', '李 小龙', '…', ''].map(initials)).toEqual(['AB', 'A', 'DÖ', 'KO', '李小', '?', '?']);
  expect(tone('@anna:a.test')).toBe(0);
});
