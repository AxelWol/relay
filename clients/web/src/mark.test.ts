import { expect, test } from 'vitest';
import { look, type Mark } from './mark';

const fresh = (m: Mark, ...seq: number[]) => seq.filter((s) => s > m.from && s <= (m.to ?? Infinity));

test('only what was not seen is new', () => {
  // Three unread messages, longer than the window.
  let m: Mark = { id: 'a', from: 5 };
  m = look(m, 8, false);
  expect(fresh(m, 5, 6, 7, 8)).toEqual([6, 7, 8]);
  // At the end; the marks stay, but an answer before one's eyes gets none.
  m = look(m, 8, true);
  m = look(m, 9, true);
  expect(fresh(m, 7, 8, 9)).toEqual([7, 8]);
  // Something arrives while reading further up.
  m = look(m, 9, false);
  m = look(m, 10, false);
  m = look(m, 11, false);
  expect(fresh(m, 8, 9, 10, 11)).toEqual([10, 11]);
});
