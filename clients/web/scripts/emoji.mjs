// Makes locales/emoji.json, the emojis both clients offer, from emojibase-data (MIT) and the names
// of the Unicode consortium in it. Needed only for new emojis: unpack the package and run
//   node scripts/emoji.mjs path/to/emojibase-data
import { readFileSync, writeFileSync } from 'node:fs';

const from = process.argv[2];
const read = (f) => JSON.parse(readFileSync(`${from}/${f}`, 'utf8'));
const [en, de] = ['en', 'de'].map((l) => ({ list: new Map(read(`${l}/data.json`).map((e) => [e.hexcode, e])), names: read(`${l}/messages.json`).groups }));

// Newer ones are empty boxes on systems of the last two years.
const NEWEST = 15.1;
/** Words to search for, each only once and without those in the name. */
const words = (e) => [...new Set((e.tags ?? []).join(' ').toLowerCase().split(/[\s,]+/))].filter((w) => w.length > 1 && !e.label.toLowerCase().includes(w)).join(' ');
const out = en.names.filter((g) => g.key !== 'component').map((g) => ({
  en: g.message[0].toUpperCase() + g.message.slice(1),
  de: de.names.find((x) => x.key === g.key).message,
  // The same people once more as women and men would make the list three times as long.
  list: [...en.list.values()].filter((e) => e.group === g.order && e.version <= NEWEST && !/\u200d[\u2640\u2642]/.test(e.emoji))
    .toSorted((a, b) => a.order - b.order).map((e) => { const d = de.list.get(e.hexcode); return [e.emoji, e.label, d.label, words(e), words(d)]; }),
}));
writeFileSync(new URL('../../../locales/emoji.json', import.meta.url), `[\n${out.map((g) => `{"en":${JSON.stringify(g.en)},"de":${JSON.stringify(g.de)},"list":[\n${g.list.map((e) => JSON.stringify(e)).join(',\n')}\n]}`).join(',\n')}\n]\n`);
console.log(out.map((g) => `${g.de}: ${g.list.length}`).join(', '));
