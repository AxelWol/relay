import { readdirSync, readFileSync } from 'node:fs';
import { expect, test } from 'vitest';
import de from '../../../locales/de.json';
import en from '../../../locales/en.json';
import { day, errorText, setLanguage, size, t } from './i18n';

const vars = (s: string) => [...s.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).toSorted();
test('both languages have the same texts with the same gaps', () => {
  expect(Object.keys(de)).toEqual(Object.keys(en));
  for (const k of Object.keys(en) as (keyof typeof en)[]) expect(vars(de[k]), k).toEqual(vars(en[k]));
});
test('every text that the interface asks for exists', () => {
  for (const f of readdirSync('src').filter((f) => /\.tsx?$/.test(f) && !f.includes('.test.'))) {
    for (const m of readFileSync(`src/${f}`, 'utf8').matchAll(/\bt\('([\w.]+)'/g)) {
      const k = m[1] ?? '';
      expect(k in en || `${k}_one` in en, `${k} in ${f}`).toBe(true);
    }
  }
});
test('plural, gaps, dates and sizes', () => {
  setLanguage('de');
  expect(t('side.unread', { n: 1 })).toBe('1 ungelesene Nachricht');
  expect(t('side.unread', { n: 3 })).toBe('3 ungelesene Nachrichten');
  expect(day('2026-12-30T10:00:00', new Date('2026-12-31T01:00:00'))).toBe('Gestern');
  expect(size(2_500_000)).toBe('2,5 MB');
  setLanguage('en');
  expect(errorText({ code: 'rate_limited' })).toContain('wait');
  expect(errorText({ code: 'surprise', message: 'xyz' })).toContain('xyz');
  expect(document.documentElement.lang).toBe('en');
});
