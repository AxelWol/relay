// Helps in the message field: formatting, lists that go on, keys. Both clients use this file. It
// changes the text through the browser's own editing, so that undo (Ctrl+Z) keeps working.
const MARK = /^(#{1,3} |[-*] |\d{1,3}\. )?/;
const LETTER = /[\p{L}\p{N}]/u;
const field = (e) => e?.matches?.('.composer textarea');

function put(e, from, to, text, start = from + text.length, end = start) {
  e.focus({ preventScroll: true });
  if (from !== to || text) {
    e.setSelectionRange(from, to);
    if (!document.execCommand?.(text ? 'insertText' : 'delete', false, text)) {
      e.setRangeText(text, from, to, 'end');
      e.dispatchEvent(new Event('input', { bubbles: true }));
    }
  }
  e.setSelectionRange(start, end);
}
/** How many `*` touch this place, looking to the left or to the right. */
function stars(v, at, step) {
  let n = 0;
  while (v[step < 0 ? at - 1 - n : at + n] === '*') n++;
  return n;
}
/** The cursor stands in something bold or italic: behind the last letter it steps out, elsewhere the marks go. */
function leave(e, size) {
  const { value: v, selectionStart: at } = e;
  const line = at ? v.lastIndexOf('\n', at - 1) + 1 : 0;
  const from = Math.min(at, line + MARK.exec(v.slice(line))[0].length);
  const marks = size === 2 ? /\*{2,3}/g : /(?<!\*)(?:\*|\*{3})(?!\*)/g;
  const before = [...v.slice(from, at).matchAll(marks)];
  const [next] = v.slice(at).split('\n', 1)[0].matchAll(marks);
  if (before.length % 2 === 0 || !next) return false;
  const last = before.at(-1);
  const open = from + last.index;
  const end = at + next.index + next[0].length;
  if (next.index === 0 && open + last[0].length < at) put(e, at, at, '', at + size);
  else put(e, open, end, v.slice(open + size, end - size), at - size);
  return true;
}
/** Bold or italic on, or off if it is on already. */
function wrap(e, mark) {
  const { value: v, selectionStart, selectionEnd } = e;
  let [a, b] = [selectionStart, selectionEnd];
  const letter = (i) => LETTER.test(v[i] ?? '');
  // Half a word cannot be bold. Without a selection the word at the cursor counts.
  const none = a === b;
  if (none && leave(e, mark.length)) return;
  if (none ? letter(a - 1) || letter(a) : letter(a - 1) && letter(a)) while (letter(a - 1)) a--;
  if (none ? letter(b - 1) || letter(b) : letter(b - 1) && letter(b)) while (letter(b)) b++;
  while (a < b && /\s/.test(v[a])) a++;
  while (a < b && /\s/.test(v[b - 1])) b--;
  // The marks may be selected, too.
  const inner = v.slice(a, b).replace(/^\*+|\*+$/g, '');
  if (inner && !inner.includes('*')) while (v[a] === '*' && v[b - 1] === '*') { a++; b--; }
  const n = Math.min(stars(v, a, -1), stars(v, b, 1), 3);
  const size = mark.length;
  if (a < b && (n === size || n === 3)) return put(e, a - size, b + size, v.slice(a, b), a - size, b - size);
  // Each line for itself, and the sign of a list or heading stays in front.
  const start = a === 0 || v[a - 1] === '\n';
  const lines = v.slice(a, b).split('\n').map((l, i) => {
    const sign = i || start ? MARK.exec(l)[0] : '';
    const text = l.slice(sign.length);
    const [, before, middle, after] = /^(\s*)(.*?)(\s*)$/.exec(text);
    return middle || a === b ? `${sign}${before}${mark}${middle}${mark}${after}` : l;
  });
  const text = lines.join('\n');
  if (lines.length > 1) return put(e, a, b, text, a, a + text.length);
  const from = a + (start ? MARK.exec(v.slice(a, b))[0].length : 0) + size;
  put(e, a, b, text, from, a + text.length - size);
}
/** Turns whole lines into a heading or a list, or back. */
function lines(e, sign) {
  const { value: v, selectionStart: a, selectionEnd: b } = e;
  const from = a ? v.lastIndexOf('\n', a - 1) + 1 : 0;
  const next = v.indexOf('\n', b);
  const to = next < 0 ? v.length : next;
  const old = v.slice(from, to).split('\n');
  const kind = (l) => MARK.exec(l)[0].replace(/\d+/, '1').replace('* ', '- ');
  const off = old.every((l) => (!l && old.length > 1) || kind(l) === sign);
  let n = 0;
  const text = old.map((l) => {
    if (!l && old.length > 1) return l;
    n++;
    return (off ? '' : sign.replace('1', n)) + l.replace(MARK, '');
  }).join('\n');
  // The cursor keeps its distance to the end of the line.
  if (a === b) put(e, from, to, text, Math.max(from, from + text.length - (to - a)));
  else put(e, from, to, text, from, from + text.length);
}
const SIGNS = { heading: '# ', subheading: '## ', bullets: '- ', numbers: '1. ' };

/** Waits until a dialog in front is gone, because it holds the focus. */
function clear(then) { if (document.querySelector('dialog:modal')) requestAnimationFrame(() => clear(then)); else then(); }

/** Buttons beside the field. `what` is a kind of format, or `insert` with a `text`. */
export function relay_write(id, what, text) {
  const go = () => {
    const e = document.getElementById(id);
    if (!e) return;
    const { value: v, selectionStart: a, selectionEnd: b } = e;
    if (what === 'bold') wrap(e, '**');
    else if (what === 'italic') wrap(e, '*');
    else if (what === 'mention') put(e, a, b, a && !/\s/.test(v[a - 1]) ? ' @' : '@');
    else if (what === 'insert') put(e, a, b, text);
    else lines(e, SIGNS[what]);
  };
  if (what === 'insert') clear(go); else go();
}
/** Puts what was chosen in the place of the word before the cursor. */
export function relay_complete(id, value) {
  const e = document.getElementById(id);
  if (!e) return;
  const at = e.selectionStart;
  put(e, at - /\S*$/.exec(e.value.slice(0, at))[0].length, at, `${value} `);
}

/** A new line in a list begins with the next sign. An empty one ends the list. */
function goOn(e) {
  const { value: v, selectionStart: a, selectionEnd: b } = e;
  const from = a ? v.lastIndexOf('\n', a - 1) + 1 : 0;
  const m = /^(?:([-*])|(\d{1,3})\.) (.*)$/.exec(v.slice(from, a));
  if (a !== b || !m) return false;
  if (m[3].trim()) put(e, a, a, `\n${m[1] ?? `${Number(m[2]) + 1}.`} `);
  else put(e, from, a, '');
  return true;
}
/** Arrow keys inside a group of buttons that is one stop for the Tab key. */
function arrows(e, group) {
  const all = [...group.querySelectorAll('button')];
  const i = all.indexOf(e.target);
  const step = { ArrowRight: 1, ArrowLeft: -1 }[e.key];
  let to;
  if (step) to = all[i + step];
  else if (e.key === 'Home') to = all[0];
  else if (e.key === 'End') to = all.at(-1);
  else if (e.key === 'ArrowUp' || e.key === 'ArrowDown') {
    const x = (b) => b.offsetLeft + b.offsetWidth / 2;
    const rows = all.filter((b) => (e.key === 'ArrowUp' ? b.offsetTop < e.target.offsetTop : b.offsetTop > e.target.offsetTop));
    const row = (e.key === 'ArrowUp' ? rows.at(-1) : rows[0])?.offsetTop;
    to = rows.filter((b) => b.offsetTop === row).toSorted((p, q) => Math.abs(x(p) - x(e.target)) - Math.abs(x(q) - x(e.target)))[0];
  } else return;
  e.preventDefault();
  to?.focus();
}
/** On a phone, Enter makes a new line, as everywhere there: it has no Shift+Enter. */
const phone = () => matchMedia('(hover: none) and (pointer: coarse)').matches;

export function relay_write_keys() {
  addEventListener('keydown', (e) => {
    const group = e.target.closest?.('[data-arrows]');
    if (group) arrows(e, group);
    if (!field(e.target) || e.isComposing) return;
    const key = e.key.toLowerCase();
    if ((e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && (key === 'b' || key === 'i')) {
      e.preventDefault();
      wrap(e.target, key === 'b' ? '**' : '*');
    } else if (e.key === 'Enter' && !e.ctrlKey && !e.metaKey && (e.shiftKey || phone())) {
      if (goOn(e.target)) e.preventDefault();
    } else if (e.key === 'Enter') {
      e.preventDefault();
      e.target.form?.requestSubmit();
    }
  });
  // A button must not take the focus from the field: phones would close the keyboard.
  addEventListener('mousedown', (e) => { if (e.target.closest?.('.format button')) e.preventDefault(); });
  // A dialog that closes gives the focus back, but browsers then put the cursor at the beginning.
  let left;
  addEventListener('focusout', ({ target: e }) => { if (field(e)) left = { e, text: e.value, at: [e.selectionStart, e.selectionEnd] }; });
  addEventListener('focusin', ({ target: e }) => { if (left?.e === e && left.text === e.value) e.setSelectionRange(...left.at); });
  // The Rust client learns here what stands before the cursor, to suggest something.
  const before = (e) => {
    const to = field(e) && document.getElementById(`${e.id}-before`);
    if (!to) return;
    const text = e.value.slice(0, e.selectionStart);
    if (to.value === text) return;
    to.value = text;
    to.dispatchEvent(new Event('input', { bubbles: true }));
  };
  addEventListener('input', (e) => before(e.target));
  document.addEventListener('selectionchange', () => before(document.activeElement));
}
