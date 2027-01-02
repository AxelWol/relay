import { type ChangeEvent, type ClipboardEvent, type KeyboardEvent, useEffect, useId, useRef, useState } from 'react';
import { relay_complete, relay_write } from '../../../crates/relay-app/src/write.js';
import { Avatar } from './Avatar';
import { errorText, t } from './i18n';
import { act, type Added, core, get, post } from './relay';
import type { ChannelView, Member, Message, Page } from './types';
import { Check, Field, Problem } from './ui';
import { address, short } from './People';
import { EmojiPicker, Help, search, Toolbar, useCommands, useEmojis } from './Write';

/** `found`: whether place, time and device can be taken out of this file. */
interface Chosen extends Added { found?: 'clean' | 'kept' | 'unknown' }
const drafts = new Map<string, string>();

/** Whether one of the names of somebody begins like this. `word` is in small letters. */
export function called(name: string, word: string): boolean {
  const n = name.toLowerCase();
  for (let i = n.indexOf(word); i >= 0; i = n.indexOf(word, i + 1)) {
    if (!/[\p{L}\p{N}]$/u.test(n.slice(0, i))) return true;
    if (!word) return false;
  }
  return false;
}
/** The word before the cursor if it starts a mention, an emoji or a command. */
export function token(text: string, at: number): { sign: '@' | '/' | ':'; word: string; from: number } | undefined {
  const before = text.slice(0, at);
  const m = /(?:^|\s)@([a-z0-9._:-]*)$/i.exec(before);
  if (m) return { sign: '@', word: (m[1] ?? '').toLowerCase(), from: at - (m[1] ?? '').length - 1 };
  const e = /(?:^|\s):(\p{L}[\p{L}\d-]+)$/u.exec(before);
  if (e) return { sign: ':', word: (e[1] ?? '').toLowerCase(), from: at - (e[1] ?? '').length - 1 };
  const c = /^\/([a-z0-9-]*)$/i.exec(before);
  return c ? { sign: '/', word: (c[1] ?? '').toLowerCase(), from: 0 } : undefined;
}
export function mentions(text: string, members: { user: string }[]): string[] {
  const words = new Set([...text.matchAll(/(?:^|[^\w])(@[a-z0-9][a-z0-9._:-]*)/g)].map((m) => (m[1] ?? '').replace(/[.:-]+$/, '')));
  return members.map((m) => m.user).filter((u) => words.has(u) || words.has(short(u)));
}

/** Those of the mentioned people who are in a large channel. */
async function named(c: ChannelView, text: string): Promise<{ user: string }[]> {
  const server = c.info.hub;
  const users = [...new Set([...text.matchAll(/(?:^|[^\w])(@[a-z0-9][a-z0-9._:-]*)/g)].flatMap((m) => address((m[1] ?? '').replace(/[.:-]+$/, ''), server) ?? []))];
  if (!users.length) return [];
  return core.api('GET', `/v1/channels/${c.id}/members?limit=200&users=${encodeURIComponent(users.slice(0, 50).join(','))}`, undefined).then((v) => (v as Page<Member>).items, () => []);
}

export function Composer({ c, thread, reply, edit, onDone, onEdit }: { c: ChannelView; /** Everything written here answers this message. */ thread?: string; reply?: Message | undefined; edit?: Message | undefined; onDone: () => void; onEdit: (m: Message) => void }) {
  const draft = thread ?? c.id;
  const label = thread ? t('thread.write') : t('write.label', { name: c.title });
  const [text, setText] = useState(() => drafts.get(draft) ?? '');
  const [cursor, setCursor] = useState(0);
  const [files, setFiles] = useState<Chosen[]>([]);
  const [problem, setProblem] = useState<string>();
  const [extra, setExtra] = useState<'emoji' | 'help'>();
  const box = useRef<HTMLTextAreaElement>(null);
  const lastTyping = useRef(0);
  const id = useId();
  const commands = useCommands(c);
  useEffect(() => { if (edit) setText(edit.body); if (edit || reply) box.current?.focus(); }, [edit, reply]);
  useEffect(() => { if (!edit) drafts.set(draft, text); }, [draft, text, edit]);
  useEffect(() => {
    // Grow with the text. field-sizing does this in some browsers already.
    const b = box.current;
    if (b && !CSS.supports?.('field-sizing', 'content')) { b.style.height = 'auto'; b.style.height = `${b.scrollHeight + 2}px`; }
  }, [text]);

  const change = (e: ChangeEvent<HTMLTextAreaElement>) => {
    setText(e.target.value);
    setCursor(e.target.selectionStart);
    if (e.target.value && Date.now() - lastTyping.current > 4000) {
      lastTyping.current = Date.now();
      void core.typing(c.id).catch(() => {});
    }
  };
  const tok = token(text, cursor);
  const emojis = useEmojis(tok?.sign === ':');
  // Large channels: this device does not know everybody, so ask.
  const large = c.info.member_count > c.info.members.length;
  const [found, setFound] = useState<Member[]>([]);
  const word = large && tok?.sign === '@' ? tok.word : undefined;
  useEffect(() => {
    if (word === undefined) return;
    let old = false;
    const timer = setTimeout(() => core.api('GET', `/v1/channels/${c.id}/members?q=${encodeURIComponent(word)}&limit=6`, undefined).then((v) => { if (!old) setFound((v as Page<Member>).items); }, () => {}), 150);
    return () => { old = true; clearTimeout(timer); };
  }, [word, c.id]);
  const options: { value: string; label: string; who?: Member }[] = !tok ? [] : tok.sign === '@'
    ? (large ? found : c.info.members).filter((m) => called(short(m.user).slice(1), tok.word) || called(m.display_name, tok.word)).slice(0, 6).map((m) => ({ value: short(m.user), label: m.display_name, who: m }))
    : tok.sign === ':' ? search(emojis, tok.word).slice(0, 8).map((e) => ({ value: e[0], label: e[1] }))
    : [{ name: 'help', help: t('write.help') }, ...commands].filter((x) => x.name.startsWith(tok.word)).slice(0, 6).map((x) => ({ value: `/${x.name}`, label: x.help }));
  const complete = (value: string) => relay_complete(id, value);

  const send = async () => {
    const body = text.trim();
    if (!body && !files.length) return;
    setProblem(undefined);
    setText('');
    if (body === '/help' && !edit) return setExtra('help');
    setFiles([]);
    box.current?.focus();
    onDone();
    if (!edit) return post({ channel: c.id, text: body, files, mentions: mentions(body, large ? await named(c, body) : c.info.members), reply_to: reply?.id ?? thread });
    try {
      await act(core.send(c.id, { type: 'edit', target: edit.id, body }));
    } catch (e) {
      setText((now) => now || body);
      onEdit(edit);
      setProblem(errorText(e));
    }
  };
  const keys = (e: KeyboardEvent) => {
    // Enter and the keys for formats: see write.js.
    if (e.key === 'Tab' && !e.shiftKey && options[0] && tok?.word && options[0].value !== text.slice(tok.from, cursor)) { e.preventDefault(); complete(options[0].value); }
    else if (e.key === 'Escape' && (edit || reply)) cancel();
  };
  const cancel = () => { if (edit) setText(''); onDone(); };
  // Copied at once: the list becomes empty when the input is cleared, and React may call the function later.
  const add = (list: FileList | null) => { const added = [...(list ?? [])].map((file) => ({ file, alt: '' })); setFiles((f) => [...f, ...added]); for (const x of added) void look(x.file); };
  // Tells before sending what stays in the file.
  const look = async (file: File) => {
    if (get().snapshot?.prefs.strip === false) return;
    const found = await core.can_clean(new Uint8Array(await file.arrayBuffer())).catch(() => 'unknown' as const);
    setFiles((f) => f.map((x) => (x.file === file ? { ...x, found } : x)));
  };
  const paste = (e: ClipboardEvent) => { if (e.clipboardData.files.length) { e.preventDefault(); add(e.clipboardData.files); } };

  if (c.info.archived) return <p className="composer quiet">{t('chat.archived')}</p>;
  if (!c.can.post) return <p className="composer quiet">{t('chat.read_only')}</p>;
  return (
    <>
    <form className={`composer ${c.info.level}`} onSubmit={(e) => { e.preventDefault(); void send(); }}>
      {(edit || reply) && (
        <p className="context">{edit ? t('write.editing') : t('msg.reply_to', { name: reply?.sender_name ?? '' })} <button type="button" className="link" onClick={cancel}>{t('common.cancel')}</button></p>
      )}
      <Problem text={problem} />
      {files.length > 0 && (
        <ul className="plain-list files">
          {files.map((f, i) => (
            <li key={i}>
              {/^(image|video|audio)\//.test(f.file.type)
                ? <Field label={t('write.alt', { name: f.file.name })} value={f.alt} optional onChange={(alt) => setFiles(files.map((x) => (x === f ? { ...x, alt } : x)))} />
                : <span>{f.file.name}</span>}
              {f.found === 'kept' && <p className="hint">{t('write.kept')}</p>}
              {f.found === 'clean' && <div className="full"><Check label={t('write.original', { name: f.file.name })} hint={t('write.cleaned')} checked={!!f.original} onChange={(original) => setFiles(files.map((x) => (x === f ? { ...x, original } : x)))} /></div>}
              <button type="button" className="plain" onClick={() => setFiles(files.filter((x) => x !== f))}>{t('write.remove_file', { name: f.file.name })}</button>
            </li>
          ))}
        </ul>
      )}
      {options.length > 0 && (
        <ul className="suggest" aria-label={t('write.suggest')}>
          {options.map((o) => <li key={o.value}><button type="button" onClick={() => complete(o.value)}>{o.who && <><Avatar user={o.who.user} name={o.who.display_name} avatar={o.who.avatar} size="small" /> </>}<strong>{o.value}</strong> {o.label}</button></li>)}
        </ul>
      )}
      <label className="sr" htmlFor={id}>{label}</label>
      <textarea ref={box} id={id} rows={1} value={text} onChange={change} onKeyDown={keys} onPaste={paste} onSelect={(e) => setCursor(e.currentTarget.selectionStart)}
        placeholder={label} aria-describedby={`${id}h`} />
      <Toolbar field={id} onEmoji={() => setExtra('emoji')} onHelp={() => setExtra('help')} />
      <div className="bar">
        <span className={`quiet small level-note ${c.info.level}`}>{t(`level.${c.info.level}`)}: {t(`level.${c.info.level}_short`)}</span>
        {!edit && <label className="button">{t('write.attach')}<input className="sr" type="file" multiple onChange={(e) => { add(e.target.files); e.target.value = ''; }} /></label>}
        <button className="primary">{edit ? t('common.save') : t('write.send')}</button>
      </div>
      <p id={`${id}h`} className="sr">{t('write.keys')}</p>
    </form>
      {extra === 'emoji' && <EmojiPicker onClose={() => setExtra(undefined)} onPick={(e) => { setExtra(undefined); relay_write(id, 'insert', e); }} />}
      {extra === 'help' && <Help c={c} commands={commands} onClose={() => setExtra(undefined)} />}
    </>
  );
}
