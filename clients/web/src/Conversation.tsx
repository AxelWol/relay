import { Fragment, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { day, t } from './i18n';
import { look, type Mark } from './mark';
import { act, core, discard, open, openAt, post, prefer, useRelay } from './relay';
import type { Message } from './types';
import { announce, IconButton, LevelIcon, Problem, useTask } from './ui';
import { Community } from './Cards';
import { Composer } from './Composer';
import { Details } from './Details';
import { gather, Viewer } from './Media';
import { doubt, MessageRow } from './Message';
import { AddPeople, PersonDialog } from './People';
import { hintText, isBlocked } from './Requests';
import { Thread } from './Thread';

const GROUP = 5 * 60_000;
/** Also lifts the block of a whole server, if that is what stops the conversation. */
async function unblock(users: string[]) {
  const all = new Set(users.flatMap((u) => [u, u.slice(u.indexOf(':') + 1)]));
  for (const who of [...all].filter((x) => isBlocked(x))) await core.block(who, false);
}

export function Conversation() {
  const { snapshot, current, timeline, pending } = useRelay();
  const c = snapshot?.channels.find((x) => x.id === current);
  const [details, setDetails] = useState(false);
  const [thread, setThread] = useState<string>();
  const [adding, setAdding] = useState(false);
  const [reply, setReply] = useState<Message>();
  const [edit, setEdit] = useState<Message>();
  const [person, setPerson] = useState<{ user: string; name: string }>();
  const [shown, setShown] = useState<{ key: string }>();
  const [atEnd, setAtEnd] = useState(true);
  const list = useRef<HTMLDivElement>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const older = useTask();
  const known = useRef<string>(undefined);
  /** What the reader had not seen when they came here. It stays marked while they are here. */
  const [mark, setMark] = useState<Mark>();
  const placed = useRef<string>(undefined);
  const news = useRef<HTMLLIElement>(null);
  const access = useTask();
  const id = c?.id;
  const messages = timeline?.messages ?? [];
  const last = messages.at(-1);
  // During the first drawing, before anything counts as read.
  if (mark?.id !== c?.id) setMark(c && { id: c.id, from: c.read_seq });
  const isNew = (m: Message) => !!mark && mark.id === id && m.seq > mark.from && m.seq <= (mark.to ?? Infinity) && !m.mine && !m.system && m.state !== 'deleted';
  const firstNew = messages.find(isNew)?.id;

  // Many new messages: begin with the first of them, not at the end.
  useLayoutEffect(() => {
    const l = list.current;
    if (!id) placed.current = undefined;
    if (!l || !timeline || placed.current === id) return;
    placed.current = id;
    const top = (news.current?.offsetTop ?? Infinity) - 8;
    if (top < l.scrollHeight - l.clientHeight - 60) { l.scrollTop = top; setAtEnd(false); }
  }, [timeline, id]);
  const lastSeq = last?.seq;
  useEffect(() => {
    // Who comes back to this window sees what arrived meanwhile.
    const away = () => { if (id && lastSeq && document.visibilityState === 'hidden') setMark({ id, from: lastSeq }); };
    document.addEventListener('visibilitychange', away);
    return () => document.removeEventListener('visibilitychange', away);
  }, [id, lastSeq]);
  useEffect(() => { setShown(undefined); setThread(undefined); setAdding(false); setReply(undefined); setEdit(undefined); known.current = undefined; setAtEnd(true); if (id) heading.current?.focus({ preventScroll: true }); }, [id]);
  // Stay at the newest message, unless the person scrolled up to read.
  useLayoutEffect(() => { const l = list.current; if (l && atEnd) l.scrollTop = l.scrollHeight; }, [timeline, pending, atEnd, id]);
  useEffect(() => {
    if (!id || !last) return;
    if (known.current && known.current !== last.id && !last.mine && last.state === 'ok' && !last.system) announce(t('msg.new_from', { name: last.via ?? last.sender_name, text: last.body || t('msg.file') }));
    known.current = last.id;
    const read = () => {
      const l = list.current;
      const caught = document.visibilityState === 'visible' && atEnd && !!l && l.scrollHeight - l.scrollTop - l.clientHeight < 60;
      setMark((m) => (m?.id === id ? look(m, last.seq, caught) : m));
      if (caught) void core.mark_read(id).then(() => {}, () => {});
    };
    read();
    document.addEventListener('visibilitychange', read);
    return () => document.removeEventListener('visibilitychange', read);
  }, [id, last, atEnd]);

  const jump = useCallback((m: string) => { if (id) void openAt(id, m); }, [id]);
  const onPerson = useCallback((user: string, name: string) => setPerson({ user, name }), []);
  const onMedia = useCallback((key: string) => setShown({ key }), []);
  const media = useMemo(() => gather(timeline?.messages ?? []), [timeline]);
  const done = useCallback(() => { setReply(undefined); setEdit(undefined); }, []);
  const onReply = useCallback((m: Message) => { setEdit(undefined); setReply(m); }, []);
  const onThread = useCallback((m: string) => { setDetails(false); setThread(m); }, []);
  const onEdit = useCallback((m: Message) => { setReply(undefined); setEdit(m); }, []);

  if (!c) return <main id="main" className="chat none" tabIndex={-1}><h1>{t('chat.pick')}</h1></main>;
  const locked = c.info.members.filter((m) => !c.can_read.includes(m.user));
  const named = (users: string[]) => users.map((u) => { const m = c.info.members.find((m) => m.user === u); return m ? `${m.display_name} (${u})` : u; }).join(', ');
  const unlisted = c.unlisted.filter((u) => !c.strangers.includes(u));
  const more = () => void older.run(async () => {
    const l = list.current;
    const before = l ? l.scrollHeight - l.scrollTop : 0;
    setAtEnd(false);
    await act(core.load_older(c.id));
    requestAnimationFrame(() => { if (l) l.scrollTop = l.scrollHeight - before; });
  });
  const star = !!snapshot?.prefs.favourites.includes(c.id);
  const byId = new Map(messages.map((m) => [m.id, m]));
  return (
    <>
      <main id="main" className="chat" tabIndex={-1}>
        <header>
          <button className="plain only-small" onClick={() => void open(undefined)}>{t('common.back')}</button>
          <div className="grow">
            <h1 ref={heading} tabIndex={-1}>{c.title}</h1>
            {c.info.topic && <p className="quiet small">{c.info.topic}</p>}
          </div>
          {!c.info.archived && <IconButton icon="star" pressed={star} label={t(star ? 'place.favourite_on' : 'place.favourite_off', { name: c.title })} onClick={() => void access.run(() => prefer({ kind: 'favourite', channel: c.id, on: !star }))} />}
          {c.can.add && <IconButton icon="add" label={t('add.title')} onClick={() => setAdding(true)} />}
          <button className="lvl" aria-expanded={details} onClick={() => { setThread(undefined); setDetails(!details); }}>
            <LevelIcon level={c.info.level} /><span>{t(`level.${c.info.level}`)}</span><span className="sr">, {t('chat.details')}</span>
          </button>
        </header>
        {c.community && <Community key={c.id} c={c} onPerson={onPerson} />}
        {!c.community && <div ref={list} className="scroll" role="region" aria-label={t('chat.messages', { name: c.title })} tabIndex={0}
          onScroll={(e) => { const l = e.currentTarget; const end = l.scrollHeight - l.scrollTop - l.clientHeight < 60; if (end !== atEnd) setAtEnd(end); }}>
          {timeline?.has_older && <button aria-disabled={older.busy} onClick={more}>{older.busy ? t('common.working') : t('chat.older')}</button>}
          {timeline && !messages.length && !pending.length && <p className="quiet">{t('chat.empty')}</p>}
          <ol>
            {messages.map((m, i) => {
              const p = messages[i - 1];
              const newDay = !p || new Date(p.at).toDateString() !== new Date(m.at).toDateString();
              const head = newDay || !p || !!p.system || p.sender !== m.sender || p.via !== m.via || Date.parse(m.at) - Date.parse(p.at) > GROUP || !!m.reply_to;
              return (
                <Fragment key={m.id}>
                  {newDay && <li className="day"><h2>{day(m.at)}</h2></li>}
                  {m.id === firstNew && <li ref={news} className="new-mark"><h2>{t('chat.new')}</h2></li>}
                  <MessageRow c={c} m={m} head={head || m.id === firstNew} fresh={isNew(m)} answer={m.reply_to ? byId.get(m.reply_to) : undefined} onReply={onReply} onEdit={onEdit} onPerson={onPerson} onJump={jump} onMedia={onMedia} onThread={onThread} />
                </Fragment>
              );
            })}
            {pending.filter((p) => p.channel === c.id).map((p, i) => (
              <li key={`p${i}`} className="message head">
                <div className="body">{p.text}{p.files.map((f) => <div key={f.file.name}>{f.file.name}</div>)}</div>
                {p.error === undefined
                  ? <span className="quiet small">{p.uploading ? t('write.uploading', { name: p.uploading }) : t('msg.sending')}</span>
                  : <div role="alert"><p className="problem">{t('msg.not_sent')} {p.error}</p><div className="buttons"><button onClick={() => void post(p)}>{t('msg.retry')}</button><button onClick={() => discard(p)}>{t('msg.discard')}</button></div></div>}
              </li>
            ))}
          </ol>
        </div>}
        {!atEnd && !c.community && <button className="to-end" onClick={() => setAtEnd(true)}>{t('chat.to_end')}</button>}
        {c.new_keys.map((u) => {
          const name = c.info.members.find((m) => m.user === u)?.display_name ?? u;
          return <div key={u} className="note warning"><p>{t('chat.new_keys', { name })}</p>{c.can.readmit && <button aria-disabled={access.busy} onClick={() => { if (!access.busy) void access.run(() => act(core.readmit(c.id, u))); }}>{t('chat.readmit', { name })}</button>}</div>;
        })}
        {c.doubts.length > 0 && <div className="note warning"><div>{c.doubts.map((d) => <p key={`${d.kind} ${d.user}`}>{doubt(d)}.</p>)}<p>{t('chat.doubt_text')}</p></div><button aria-disabled={access.busy} onClick={() => { if (!access.busy) void access.run(() => act(core.settle_doubts(c.id))); }}>{t('chat.doubt_done')}</button></div>}
        {c.level_changed && <p className="note warning">{t('error.level_changed')}</p>}
        {c.strangers.length > 0 && <div className="note warning"><p>{t('chat.strangers', { names: named(c.strangers) })}</p><button aria-disabled={access.busy} onClick={() => { if (!access.busy) void access.run(() => act(core.accept_readers(c.id, c.strangers))); }}>{t('chat.strangers_accept')}</button></div>}
        {unlisted.length > 0 && <p className="note warning">{t('chat.unlisted', { names: named(unlisted) })}</p>}
        {c.changed.map((u) => {
          const name = c.info.members.find((m) => m.user === u)?.display_name ?? u;
          return <div key={u} className="note warning"><p>{t('msg.identity', { name })}</p><button onClick={() => onPerson(u, name)}>{t('msg.check')}</button></div>;
        })}
        {c.broken && <div className="note warning"><p>{t('chat.broken')}</p>{c.can.renew && <button aria-disabled={access.busy} onClick={() => { if (!access.busy) void access.run(() => act(core.renew_encryption(c.id))); }}>{t('chat.renew')}</button>}</div>}
        <Problem text={access.error} />
        {c.hints.map((h) => <p key={h.kind} className="note warning">{hintText(h)}</p>)}
        {c.blocked && <div className="note"><p>{t('block.now', { name: c.title })}</p><button aria-disabled={access.busy} onClick={() => { if (!access.busy) void access.run(() => act(unblock(c.info.members.map((m) => m.user)))); }}>{t('block.undo')}</button></div>}
        {!!c.info.invited?.length && <p className="note">{t('req.invited', { names: c.info.invited.map((i) => i.display_name).join(', ') })}</p>}
        {c.waiting && <p className="note">{t('chat.waiting')}</p>}
        {!c.waiting && locked.length > 0 && (
          <details className="note"><summary>{t('chat.no_access', { n: locked.length, names: locked.map((m) => m.display_name).join(', ') })}</summary><p>{t('chat.no_access_text')}</p></details>
        )}
        <p className="typing quiet small">{c.typing.length > 0 && t('chat.typing', { n: c.typing.length, names: c.typing.join(', ') })}</p>
        {!c.community && <Composer key={c.id} c={c} reply={reply} edit={edit} onDone={done} onEdit={onEdit} />}
      </main>
      {details && <Details key={c.id} c={c} onClose={() => { setDetails(false); heading.current?.focus(); }} onPerson={onPerson} />}
      {thread && <Thread key={thread} c={c} id={thread} onClose={() => { setThread(undefined); heading.current?.focus(); }} onPerson={onPerson} onMedia={onMedia} />}
      {adding && <AddPeople c={c} onClose={() => setAdding(false)} />}
      {shown && media.some((x) => x.key === shown.key) && <Viewer channel={c.id} items={media} start={shown} onClose={() => setShown(undefined)} />}
      {person && <PersonDialog {...person} onClose={() => setPerson(undefined)} />}
    </>
  );
}
