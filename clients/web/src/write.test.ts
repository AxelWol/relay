import { beforeEach, expect, test } from 'vitest';
import { type Format, relay_complete, relay_write, relay_write_keys } from '../../../crates/relay-app/src/write.js';
import { type Lang, LANGUAGES, setLanguage, t } from './i18n';
import { loadEmojis, search } from './Write';

let field: HTMLTextAreaElement;
let sent = 0;
relay_write_keys();
beforeEach(() => {
  Object.assign(window, { matchMedia: () => ({ matches: false }) });
  document.body.innerHTML = '<form class="composer"><textarea id="f"></textarea></form>';
  field = document.querySelector('textarea') as HTMLTextAreaElement;
  sent = 0;
  (field.form as HTMLFormElement).requestSubmit = () => { sent++; };
});
/** `|` stands for the cursor, or for both ends of the selection. */
function set(text: string) {
  const [a = '', b = '', c] = text.split('|');
  field.value = a + b + (c ?? '');
  field.setSelectionRange(a.length, c === undefined ? a.length : a.length + b.length);
}
function now() {
  const { value: v, selectionStart: a, selectionEnd: b } = field;
  return a === b ? `${v.slice(0, a)}|${v.slice(a)}` : `${v.slice(0, a)}|${v.slice(a, b)}|${v.slice(b)}`;
}
const does = (what: Format, from: string) => { set(from); relay_write('f', what); return now(); };
const key = (init: KeyboardEventInit) => { const e = new KeyboardEvent('keydown', { bubbles: true, cancelable: true, ...init }); field.dispatchEvent(e); return e.defaultPrevented; };

test.each<[Format, string, string]>([
  ['bold', 'Hallo |Welt|', 'Hallo **|Welt|**'],
  ['bold', 'Hallo **|Welt|**', 'Hallo |Welt|'],
  ['bold', 'Hallo |**Welt**|', 'Hallo |Welt|'],
  ['bold', 'Hallo |Welt |jetzt', 'Hallo **|Welt|** jetzt'],
  ['bold', 'Hallo We|lt', 'Hallo **|Welt|**'],
  ['bold', 'Hallo |', 'Hallo **|**'],
  ['bold', 'Hallo **|**', 'Hallo |'],
  // Press, write, press again: the cursor steps out.
  ['bold', '**zwei Worte|** danach', '**zwei Worte**| danach'],
  ['bold', '**zwei Wo|rte** danach', 'zwei Wo|rte danach'],
  ['italic', '**|fett|**', '***|fett|***'],
  ['italic', '***|fett|***', '**|fett|**'],
  ['bold', '***|fett|***', '*|fett|*'],
  ['italic', '* |', '* *|*'],
  ['bold', '|- eins\n- zwei|', '|- **eins**\n- **zwei**|'],
  ['bold', '|- eins|', '- **|eins|**'],
  ['bullets', '|eins\n\nzwei|', '|- eins\n\n- zwei|'],
  ['bullets', '|- eins\n* zwei|', '|eins\nzwei|'],
  ['numbers', '|- eins\n- zwei|', '|1. eins\n2. zwei|'],
  ['numbers', 'vor\nei|ns\nnach', 'vor\n1. ei|ns\nnach'],
  ['heading', '|', '# |'],
  ['heading', '## Pl|an', '# Pl|an'],
  ['heading', '# Pl|an', 'Pl|an'],
  ['mention', 'Hallo|', 'Hallo @|'],
  ['mention', 'Hallo |', 'Hallo @|'],
])('%s: %s', (what, from, to) => expect(does(what, from)).toBe(to));

test('a suggestion takes the place of the word at the cursor', () => {
  set('Hallo @an|, wie geht es');
  relay_complete('f', '@anna');
  expect(now()).toBe('Hallo @anna |, wie geht es');
});
test('Enter sends, and with Shift a list goes on', () => {
  set('- eins|');
  expect(key({ key: 'Enter', shiftKey: true })).toBe(true);
  expect(now()).toBe('- eins\n- |');
  expect(key({ key: 'Enter', shiftKey: true })).toBe(true);
  expect(now()).toBe('- eins\n|');
  set('9. neun|');
  key({ key: 'Enter', shiftKey: true });
  expect(now()).toBe('9. neun\n10. |');
  // Ordinary text: the browser makes the line.
  set('Text|');
  expect(key({ key: 'Enter', shiftKey: true })).toBe(false);
  expect(sent).toBe(0);
  key({ key: 'Enter' });
  expect(sent).toBe(1);
  key({ key: 'Enter', isComposing: true });
  expect(sent).toBe(1);
  Object.assign(window, { matchMedia: () => ({ matches: true }) });
  expect(key({ key: 'Enter' })).toBe(false);
  expect(sent).toBe(1);
});
test('keys for bold and italic', () => {
  set('|a|');
  key({ key: 'b', ctrlKey: true });
  key({ key: 'I', metaKey: true });
  expect(now()).toBe('***|a|***');
});
test('emojis: found by their name in the language of the person, and short enough to react with', async () => {
  await setLanguage('de');
  let all = await loadEmojis();
  expect(search(all, 'herz').slice(0, 12).map((e) => e[0])).toContain('❤️');
  expect(search(all, 'Daumen hoch')[0]?.[0]).toMatch(/^👍/);
  await setLanguage('en');
  all = await loadEmojis();
  expect(search(all, 'thumbs up')[0]?.[0]).toMatch(/^👍/);
  expect(search(all, 'nothing like this')).toEqual([]);
  const list = all.flatMap((g) => g.list);
  expect(list.length).toBeGreaterThan(1500);
  expect(new Set(list.map((e) => e[0])).size).toBe(list.length);
  for (const e of list) expect(e[1] && new TextEncoder().encode(e[0]).length <= 32, e[0]).toBe(true);
});
test('emojis: the example in the help finds something in every language', async () => {
  for (const l of Object.keys(LANGUAGES) as Lang[]) {
    await setLanguage(l);
    const word = /:([\p{L}]+)$/u.exec(t('help.emoji'))?.[1] ?? '';
    const all = await loadEmojis();
    expect(all.flatMap((g) => g.list).every((e) => e[1]), l).toBe(true);
    expect(all.at(-1)?.list.at(-1)?.[0], l).toBe('🏴󠁧󠁢󠁷󠁬󠁳󠁿');
    expect(search(all, word).length, `${l}: ${word}`).toBeGreaterThan(0);
  }
  await setLanguage('en');
});
