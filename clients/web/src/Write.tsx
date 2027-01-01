// Helps for writing: the buttons below the message field, emojis and the help page.
import { type ReactNode, useEffect, useMemo, useState } from 'react';
import { type Format, relay_write } from '../../../crates/relay-app/src/write.js';
import { language, t } from './i18n';
import { askBot, core, useRelay } from './relay';
import type { ChannelView } from './types';
import { Dialog, Field, Problem, useTask } from './ui';

export interface Command { name: string; help: string }
/** The emoji, its name in the language of the person, and more words to search for. */
type Entry = [emoji: string, name: string, words: string];
export interface Group { name: string; list: Entry[] }

let loaded: { lang: string; all: Promise<Group[]> } | undefined;
export async function loadEmojis(): Promise<Group[]> {
  const [list, own] = await Promise.all([
    import('../../../locales/emoji.json').then((m) => m.default),
    import(`../../../locales/emoji/${language()}.json`).then((m: { default: { groups: string[]; names: [string, string][] } }) => m.default),
  ]);
  const names = own.names.values();
  return list.map((g, i) => ({ name: own.groups[i] ?? '', list: g.map((e): Entry => [e, ...(names.next().value ?? ['', ''])] as Entry) }));
}
/** Loaded when somebody needs it, because the list is long. */
export function useEmojis(wanted: boolean): Group[] {
  const [all, setAll] = useState<Group[]>([]);
  useEffect(() => {
    if (!wanted) return;
    if (loaded?.lang !== language()) loaded = { lang: language(), all: loadEmojis() };
    void loaded.all.then(setAll, () => { loaded = undefined; });
  }, [wanted]);
  return all;
}
/** The best ones first: the word in the name, then in the other words, then somewhere inside. */
export function search(all: Group[], text: string): Entry[] {
  const words = text.toLowerCase().split(/\s+/).filter(Boolean);
  if (!words.length) return [];
  const rank = (e: Entry) => {
    const name = ` ${e[1].toLowerCase()} `;
    const more = ` ${e[2]} `;
    return Math.max(...words.map((w) => [name.includes(` ${w} `), more.includes(` ${w} `), name.includes(` ${w}`), more.includes(` ${w}`), name.includes(w)].indexOf(true) >>> 0));
  };
  return all.flatMap((g) => g.list).map((e) => ({ e, r: rank(e) })).filter((x) => x.r < 5).toSorted((a, b) => a.r - b.r).map((x) => x.e);
}

export function EmojiPicker({ onPick, onClose }: { onPick: (emoji: string) => void; onClose: () => void }) {
  const all = useEmojis(true);
  const [text, setText] = useState('');
  const [at, setAt] = useState(0);
  const found = useMemo(() => search(all, text), [all, text]);
  const word = text.trim();
  const group = all[at];
  const list = word ? found : group?.list ?? [];
  return (
    <Dialog title={t('emoji.title')} onClose={onClose}>
      <form onSubmit={(e) => { e.preventDefault(); if (found[0]) onPick(found[0][0]); }}>
        <Field label={t('emoji.search')} value={text} onChange={setText} focus />
      </form>
      <p role="status" className="hint">{word && t('emoji.found', { n: found.length })}</p>
      {!word && (
        <nav className="areas" aria-label={t('emoji.title')}>
          {all.map((g, i) => <button key={g.name} title={g.name} aria-label={g.name} aria-current={i === at ? 'true' : undefined} onClick={() => setAt(i)}>{g.list[0]?.[0]}</button>)}
        </nav>
      )}
      {group && (
        <div className="emojis" role="group" aria-label={word ? t('emoji.title') : group.name} data-arrows>
          {list.map((e, i) => <button key={e[0]} type="button" tabIndex={i ? -1 : 0} title={e[1]} aria-label={e[1]} onClick={() => onPick(e[0])}>{e[0]}</button>)}
        </div>
      )}
    </Dialog>
  );
}

const Icon = ({ d }: { d: string }) => <svg viewBox="0 0 20 20" width="20" height="20"><path d={d} /></svg>;
const BUTTONS: [Format, ReactNode][] = [
  ['bold', 'B'], ['italic', <span key="i" className="bend">I</span>], ['heading', 'H'], ['subheading', <span key="s" className="low">H</span>],
  ['bullets', <Icon key="b" d="M8 5h9M8 10h9M8 15h9M3 5h.01M3 10h.01M3 15h.01" />],
  ['numbers', <Icon key="n" d="M9 5h8M9 10h8M9 15h8M3 3.5 4.5 3v4M3 12.5c1-1.5 3-.5 2 1L3 16h2.5" />],
  ['mention', '@'],
];
const KEYS: Partial<Record<Format, string>> = { bold: 'Control+B', italic: 'Control+I' };
export function Toolbar({ field, onEmoji, onHelp }: { field: string; onEmoji: () => void; onHelp: () => void }) {
  return (
    <div className="format" role="toolbar" aria-label={t('write.format')} aria-controls={field} data-arrows>
      {BUTTONS.map(([what, sign], i) => (
        <button key={what} type="button" tabIndex={i ? -1 : 0} className={what === 'mention' ? 'apart' : undefined} title={t(`write.${what}`)} aria-label={t(`write.${what}`)} aria-keyshortcuts={KEYS[what]} onClick={() => relay_write(field, what)}>
          <span aria-hidden="true">{sign}</span>
        </button>
      ))}
      <button type="button" tabIndex={-1} title={t('write.emoji')} aria-label={t('write.emoji')} onClick={onEmoji}><span aria-hidden="true"><Icon d="M10 2.5a7.5 7.5 0 1 0 0 15 7.5 7.5 0 0 0 0-15ZM7.5 8h.01M12.5 8h.01M6.5 12c1.5 2.5 5.5 2.5 7 0" /></span></button>
      <button type="button" tabIndex={-1} title={t('write.help')} aria-label={t('write.help')} onClick={onHelp}><span aria-hidden="true">?</span></button>
    </div>
  );
}

const Facts = ({ rows }: { rows: [string, ReactNode][] }) => (
  <dl className="facts">{rows.map(([k, v]) => <div key={k}><dt><code>{k}</code></dt><dd>{v}</dd></div>)}</dl>
);
export function Help({ c, commands, onClose }: { c: ChannelView; commands: Command[]; onClose: () => void }) {
  const x = t('help.sample');
  const server = useRelay().snapshot?.server;
  const task = useTask();
  return (
    <Dialog title={t('write.help')} onClose={onClose} look="wide">
      <section>
        <h3>{t('help.format')}</h3>
        <p className="hint">{t('help.format_text')}</p>
        <Facts rows={[[`**${x}**`, <strong key="b">{t('write.bold')}</strong>], [`*${x}*`, <em key="i">{t('write.italic')}</em>], [`# ${x}`, t('write.heading')], [`## ${x}`, t('write.subheading')], [`- ${x}`, t('write.bullets')], [`1. ${x}`, t('write.numbers')], [`\`${x}\``, <code key="c">{t('help.code')}</code>], [`\`\`\`${x}\`\`\``, t('help.block')]]} />
      </section>
      <section>
        <h3>{t('help.insert')}</h3>
        <Facts rows={[[`@${t('help.name')}`, t('help.mention')], [`:${t('help.word')}`, t('help.emoji')]]} />
        <p className="hint">{t('help.tab')}</p>
      </section>
      <section>
        <h3>{t('help.commands')}</h3>
        <p className="hint">{t('help.commands_text')}</p>
        <Facts rows={[['/help', t('help.help')], ...commands.map((k): [string, ReactNode] => [`/${k.name}`, k.help])]} />
        {c.info.level !== 'open' ? <p className="hint">{t('help.encrypted')}</p> : !commands.length && <p className="hint">{t('help.none')}</p>}
      </section>
      <section>
        <h3>{t('help.bots')}</h3>
        <p>{t('help.bots_text')}</p>
        {server?.welcome_bot && !c.bot && <div className="buttons"><button onClick={() => void task.run(async () => { await askBot(); onClose(); })}>{t('help.ask_bot')}</button></div>}
        <Problem text={task.error} />
      </section>
      <section>
        <h3>{t('help.keys')}</h3>
        <Facts rows={[['Enter', t('help.send')], ['Shift+Enter', t('help.line')], ['Ctrl+B, ⌘+B', t('write.bold')], ['Ctrl+I, ⌘+I', t('write.italic')]]} />
        <p className="hint">{t('help.phone')}</p>
      </section>
    </Dialog>
  );
}

/** What the server offers in this conversation. It can only read postcards. */
export function useCommands({ id, info: { level } }: ChannelView): Command[] {
  const open = level === 'open';
  const [commands, setCommands] = useState<Command[]>([]);
  useEffect(() => { if (open) core.api('GET', `/v1/commands?channel=${id}`, undefined).then((v) => setCommands((v as Command[]).filter((c) => c.name !== 'help')), () => {}); }, [open, id]);
  return open ? commands : [];
}
