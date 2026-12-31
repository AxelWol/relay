// Makes the emojis both clients offer from emojibase-data (MIT) and the names of the Unicode
// consortium in it: locales/emoji.json has the emojis by group, locales/emoji/<language>.json the
// names in the same order. Needed only for new emojis or languages: unpack the package and run
//   node scripts/emoji.mjs path/to/emojibase-data
import { mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';

const from = process.argv[2];
const to = new URL('../../../locales/', import.meta.url);
const read = (f) => JSON.parse(readFileSync(`${from}/${f}`, 'utf8'));
const languages = readdirSync(to).filter((f) => /^[a-z]{2}\.json$/.test(f)).map((f) => f.slice(0, 2));
const lines = (list) => `[\n${list.map((x) => JSON.stringify(x)).join(',\n')}\n]`;
const upper = (s) => s[0].toUpperCase() + s.slice(1);

// Newer ones are empty boxes on systems of the last two years.
const NEWEST = 15.1;
// The same people once more as women and men would make the list three times as long.
const all = read('en/data.json').filter((e) => e.version <= NEWEST && !/\u200d[\u2640\u2642]/.test(e.emoji)).toSorted((a, b) => a.order - b.order);
const groups = read('en/messages.json').groups.filter((g) => g.key !== 'component').map((g) => ({ key: g.key, list: all.filter((e) => e.group === g.order) }));
writeFileSync(new URL('emoji.json', to), `${lines(groups.map((g) => g.list.map((e) => e.emoji)))}\n`);

/** Words to search for, each only once and without those in the name. */
const words = (e) => [...new Set((e.tags ?? []).join(' ').toLowerCase().split(/[\s,]+/))].filter((w) => w.length > 1 && !e.label.toLowerCase().includes(w)).join(' ');
mkdirSync(new URL('emoji/', to), { recursive: true });
for (const l of languages) {
  const own = new Map(read(`${l}/data.json`).map((e) => [e.hexcode, e]));
  const titles = read(`${l}/messages.json`).groups;
  const names = groups.flatMap((g) => g.list).map((e) => own.get(e.hexcode) ?? e).map((e) => [e.label, words(e)]);
  writeFileSync(new URL(`emoji/${l}.json`, to), `{"groups":${JSON.stringify(groups.map((g) => upper(titles.find((x) => x.key === g.key).message)))},"names":${lines(names)}}\n`);
}
console.log(`${groups.flatMap((g) => g.list).length} emojis, ${languages.join(', ')}`);
