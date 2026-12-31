import { readdirSync, readFileSync } from 'node:fs';
import { expect, test } from 'vitest';
import en from '../../../locales/en.json';
import { choose, day, errorText, type Lang, LANGUAGES, setLanguage, size, t } from './i18n';

const vars = (s: string) => [...s.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).toSorted();
const languages = Object.keys(LANGUAGES) as Lang[];
test('all languages have the same texts with the same gaps', () => {
  expect(readdirSync('../../locales').filter((f) => /^..\.json$/.test(f)).map((f) => f.slice(0, 2)).toSorted()).toEqual(languages);
  for (const l of languages) {
    const own = JSON.parse(readFileSync(`../../locales/${l}.json`, 'utf8')) as Record<string, string>;
    // Only Polish has a form of its own for 2 to 4.
    const few = Object.keys(own).filter((k) => k.endsWith('_few'));
    expect(few.map((k) => k.replace(/few$/, 'other')), l).toEqual(l === 'pl' ? Object.keys(en).filter((k) => k.endsWith('_other')) : []);
    expect(Object.keys(own).filter((k) => !few.includes(k)), l).toEqual(Object.keys(en));
    for (const k of Object.keys(en) as (keyof typeof en)[]) expect(vars(own[k] ?? ''), `${l} ${k}`).toEqual(vars(en[k]));
    for (const k of few) expect(vars(own[k] ?? ''), `${l} ${k}`).toEqual(vars(en[k.replace(/few$/, 'other') as keyof typeof en]));
  }
});
test('the language is the chosen one, or the first of the browser that Relay knows', () => {
  expect(choose([null, 'ja', 'fr-CA', 'de'])).toBe('fr');
  expect(choose(['pl', 'de'])).toBe('pl');
  expect(choose(['ja'])).toBe('en');
});
test('a later choice wins, even if its texts arrive first', async () => {
  await Promise.all([setLanguage('fr'), setLanguage('en')]);
  expect(t('common.save')).toBe('Save');
});
test('every text that the interface asks for exists', () => {
  for (const f of readdirSync('src').filter((f) => /\.tsx?$/.test(f) && !f.includes('.test.'))) {
    for (const m of readFileSync(`src/${f}`, 'utf8').matchAll(/\bt\('([\w.]+)'/g)) {
      const k = m[1] ?? '';
      expect(k in en || `${k}_one` in en, `${k} in ${f}`).toBe(true);
    }
  }
});
test('plural, gaps, dates and sizes', async () => {
  await setLanguage('pl');
  expect([1, 2, 5, 12, 22].map((n) => t('details.group_people', { n }))).toEqual(['1 osoba', '2 osoby', '5 osób', '12 osób', '22 osoby']);
  await setLanguage('fr');
  expect([0, 1, 2].map((n) => t('details.group_people', { n }))).toEqual(['0 personne', '1 personne', '2 personnes']);
  await setLanguage('pt');
  expect([0, 1, 2].map((n) => t('details.group_people', { n }))).toEqual(['0 pessoas', '1 pessoa', '2 pessoas']);
  expect(document.documentElement.lang).toBe('pt-PT');
  await setLanguage('de');
  expect(t('side.unread', { n: 1 })).toBe('1 ungelesene Nachricht');
  expect(t('side.unread', { n: 3 })).toBe('3 ungelesene Nachrichten');
  expect(day('2026-12-30T10:00:00', new Date('2026-12-31T01:00:00'))).toBe('Gestern');
  expect(size(2_500_000)).toBe('2,5 MB');
  await setLanguage('en');
  expect(errorText({ code: 'rate_limited' })).toContain('wait');
  expect(errorText({ code: 'surprise', message: 'xyz' })).toContain('xyz');
  expect(document.documentElement.lang).toBe('en');
});
