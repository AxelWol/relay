import { Fragment, memo, useEffect, useState } from 'react';
import { Avatar } from './Avatar';
import { FaceButton } from './Cards';
import { dateTime, errorText, size, t, time, when } from './i18n';
import { blobUrl, kindOf, loads, saveFile, Thumb } from './Media';
import { act, core } from './relay';
import { type Attachment, type Block, type ChannelView, type Doubt, INLINE, type Message, type Span } from './types';
import { Dialog, Field, Form, Check, Problem, useAsk, useTask } from './ui';
import { short } from './People';
import { Warnings } from './Requests';
import { EmojiPicker } from './Write';

function Piece({ s }: { s: Span }) {
  const text = s.style === 'code' ? <code>{s.text}</code>
    : s.style === 'mention' ? <span className="mention">{s.text}</span>
    : s.style === 'link' ? <a href={s.text} target="_blank" rel="noopener noreferrer nofollow">{s.text}</a>
    : <span>{s.text}</span>;
  const leaning = s.italic ? <em>{text}</em> : text;
  return s.bold ? <strong>{leaning}</strong> : leaning;
}
const pieces = (spans: Span[]) => spans.map((s, i) => <Piece key={i} s={s} />);
/** Headings begin with h3: h1 is the conversation, h2 the day. */
const HEADS = ['h3', 'h4', 'h5'] as const;
export function Text({ blocks }: { blocks: Block[] }) {
  return blocks.map((b, i) => {
    if (b.kind === 'code') return <pre key={i} tabIndex={0}><code>{b.text}</code></pre>;
    if (b.kind === 'heading') { const H = HEADS[b.depth - 1] ?? 'h5'; return <H key={i} className={`size${b.size}`}>{pieces(b.spans)}</H>; }
    if (b.kind === 'text') return <Fragment key={i}>{pieces(b.spans)}</Fragment>;
    const items = b.items.map((x, n) => <li key={n}>{pieces(x)}</li>);
    return b.start === null ? <ul key={i}>{items}</ul> : <ol key={i} start={b.start}>{items}</ol>;
  });
}

function File({ channel, a, trusted, onOpen }: { channel: string; a: Attachment; trusted: boolean; onOpen: () => void }) {
  const [url, setUrl] = useState<string>();
  const [problem, setProblem] = useState<string>();
  const kind = kindOf(a);
  const audio = !kind && INLINE.has(a.mime);
  useEffect(() => () => { if (url) URL.revokeObjectURL(url); }, [url]);
  const listen = async () => { try { setUrl(await blobUrl(channel, a)); } catch (e) { setProblem(errorText(e)); } };
  const save = async () => { try { await saveFile(channel, a, url); } catch (e) { setProblem(errorText(e)); } };
  const about = { name: a.name, size: size(a.size) };
  return (
    <figure className="file">
      {kind && <Thumb channel={channel} a={a} kind={kind} auto={loads(a, trusted)} onOpen={onOpen} />}
      {/* The sender's description stands in for captions, which nobody writes for a chat recording. */}
      {/* oxlint-disable-next-line jsx-a11y/media-has-caption */}
      {url && audio && <audio src={url} controls aria-label={a.alt || a.name} />}
      {a.alt && kind !== 'image' && <figcaption>{a.alt}</figcaption>}
      <div className="buttons">
        {audio && !url && <button onClick={() => void listen()}>{t('file.open', about)}</button>}
        <button className="plain" onClick={() => void save()}>{t('file.save', about)}</button>
      </div>
      <Problem text={problem} />
    </figure>
  );
}

const QUICK = ['👍', '❤️', '😄', '🎉', '👀', '✅'];
export interface Row { c: ChannelView; m: Message; head: boolean; fresh: boolean; answer?: Message | undefined; onReply: (m: Message) => void; onEdit: (m: Message) => void; onPerson: (user: string, name: string) => void; onJump: (id: string) => void; onMedia: (key: string) => void;
  /** Opens the thread of a message. Not given inside a thread. */
  onThread?: (id: string) => void }

/** One sentence about a place where not everybody sees the same. */
export const doubt = (d: { kind: Doubt; user: string | null }) => t(`sys.${d.kind}${d.user ? '_by' : ''}`, { user: d.user ?? '' });

export const MessageRow = memo(function MessageRow({ c, m, head, fresh, answer, onReply, onEdit, onPerson, onJump, onMedia, onThread }: Row) {
  // The same message can be on the screen twice.
  const pre = onThread ? 'm' : 't';
  const [open, setOpen] = useState(false);
  const [report, setReport] = useState(false);
  const [more, setMore] = useState(false);
  const [shown, setShown] = useState(false);
  const task = useTask();
  const ask = useAsk();
  const by = m.sender_name;
  if (m.system) {
    const s = m.system;
    if (s.kind === 'several' && s.group) return <li id={`${pre}-${m.id}`} className="system">{t('sys.several_group', { group: s.group, added: s.added, removed: s.removed })} <time dateTime={m.at}>{time(m.at)}</time></li>;
    if (s.kind === 'missing' || s.kind === 'order' || s.kind === 'differs' || s.kind === 'changed') return <li id={`${pre}-${m.id}`} className="system doubt">{doubt({ kind: s.kind, user: 'user' in s ? s.user : null })}</li>;
    const vars = { by, added: 'added' in s ? s.added : 0, removed: 'removed' in s ? s.removed : 0, user: 'user' in s ? s.user ?? '' : '', role: 'role' in s ? t(`role.${s.role}`) : '' };
    return <li id={`${pre}-${m.id}`} className="system">{t(`sys.${s.kind}`, vars)} <time dateTime={m.at}>{time(m.at)}</time></li>;
  }
  if (m.hidden && !shown) return <li id={`${pre}-${m.id}`} className="system" tabIndex={-1}>{t('block.hidden')} <button className="link" onClick={() => setShown(true)}>{t('block.show')}</button></li>;
  const readable = m.state === 'ok' || m.state === 'identity_changed';
  const react = (emoji: string, remove: boolean) => { setOpen(false); void task.run(() => act(core.send(c.id, { type: 'reaction', target: m.id, emoji, remove }))); };
  const names = (users: string[]) => users.map((u) => c.info.members.find((x) => x.user === u)?.display_name ?? short(u)).join(', ');
  const gone = m.gone?.kind === 'by' ? t('msg.deleted_by', { name: m.gone.user }) : t(({ expired: 'msg.expired', unsigned: 'msg.unsigned' } as Record<string, string>)[m.gone?.kind ?? ''] ?? 'msg.deleted');
  const status = { deleted: 'msg.deleted', no_key: 'msg.no_key', forged: 'msg.forged' }[m.state as string];
  return (
    <li id={`${pre}-${m.id}`} className={`message${m.mentions_me ? ' for-me' : ''}${fresh ? ' fresh' : ''}${head ? ' head' : ''}`} tabIndex={-1}>
      {head && <FaceButton onClick={() => onPerson(m.sender, by)}><Avatar user={m.via ? m.via : m.sender} name={m.via ?? by} avatar={m.via ? null : m.sender_avatar} /></FaceButton>}
      {head
        ? (
          <p className="by">
            <button className="name" onClick={() => onPerson(m.sender, by)} title={m.sender}>{m.via ?? by}</button>
            {m.via && <span className="tag">{t('msg.via', { name: by === m.sender ? short(m.sender) : by })}</span>}
            {m.bot && <span className="tag">{t('msg.bot')}</span>}
            <time dateTime={m.at}>{time(m.at)}</time>
            {fresh && <span className="tag new">{t('chat.new_mark')}</span>}
          </p>
        )
        : <span className="sr">{by}, {time(m.at)}{fresh && `, ${t('chat.new_mark')}`}</span>}
      {m.written && <p className="quiet small">{t('msg.written', { time: dateTime(m.written) })}</p>}
      {m.state === 'identity_changed' && <p className="warning">{t('msg.identity', { name: by })} <button onClick={() => onPerson(m.sender, by)}>{t('msg.check')}</button></p>}
      {m.reply_to && readable && (answer || onThread) && (
        <button className="quote" onClick={() => onJump(m.reply_to ?? '')}>{answer ? <><strong>{answer.sender_name}</strong> {answer.body.slice(0, 120) || t('msg.file')}</> : t('msg.reply_gone')}</button>
      )}
      {status ? <p className="quiet"><em>{m.state === 'deleted' ? gone : t(status)}</em></p> : m.body && <div className="body"><Text blocks={m.blocks} />{m.edited && <span className="quiet small"> ({t('msg.edited')})</span>}</div>}
      {readable && <Warnings list={m.warnings} />}
      {readable && m.attachments.length > 0 && <div className="file-row">{m.attachments.map((a, i) => <File key={a.blob} channel={c.id} a={a} trusted={m.trusted} onOpen={() => onMedia(`${m.id}/${i}`)} />)}</div>}
      {m.reactions.length > 0 && (
        <ul className="reactions">
          {m.reactions.map((r) => (
            <li key={r.emoji}><button aria-pressed={r.mine} aria-label={t('msg.reaction', { n: r.users.length, emoji: r.emoji, names: names(r.users) })} title={names(r.users)} onClick={() => react(r.emoji, r.mine)}>{r.emoji} {r.users.length}</button></li>
          ))}
        </ul>
      )}
      {onThread && m.answers > 0 && (
        <button className="link answers" onClick={() => onThread(m.id)}>{t('msg.answers', { n: m.answers, time: m.last_answer ? when(m.last_answer) : '' })}</button>
      )}
      {readable && (
        <div className="actions">
          <button className="plain toggle" aria-expanded={open} aria-label={t('msg.actions', { name: by })} onClick={() => setOpen(!open)}>•••</button>
          {open && (
            <div className="buttons" role="group" aria-label={t('msg.actions', { name: by })}>
              {c.can.post && QUICK.map((e) => <button key={e} aria-label={t('msg.react', { emoji: e })} onClick={() => react(e, m.reactions.some((r) => r.emoji === e && r.mine))}>{e}</button>)}
              {c.can.post && <button aria-label={t('emoji.more')} title={t('emoji.more')} onClick={() => setMore(true)}>+</button>}
              {c.can.post && <button onClick={() => { setOpen(false); onReply(m); }}>{t('msg.reply')}</button>}
              {onThread && m.thread && <button onClick={() => { setOpen(false); onThread(m.thread ?? m.id); }}>{t('msg.thread')}</button>}
              {m.mine && c.can.post && <button onClick={() => { setOpen(false); onEdit(m); }}>{t('msg.edit')}</button>}
              {(m.mine || c.can.moderate) && <button onClick={async () => { if (await ask(t('msg.delete_ask'), t('msg.delete'))) void task.run(() => act(core.delete(c.id, m.id))); }}>{t('msg.delete')}</button>}
              {!m.mine && <button onClick={() => setReport(true)}>{t('msg.report')}</button>}
            </div>
          )}
        </div>
      )}
      <Problem text={task.error} />
      {more && <EmojiPicker onClose={() => setMore(false)} onPick={(e) => { setMore(false); react(e, m.reactions.some((r) => r.emoji === e && r.mine)); }} />}
      {report && <Report c={c} m={m} onClose={() => setReport(false)} />}
    </li>
  );
});

function Report({ c, m, onClose }: { c: ChannelView; m: Message; onClose: () => void }) {
  const [reason, setReason] = useState('');
  const [share, setShare] = useState(false);
  const [done, setDone] = useState(false);
  const task = useTask();
  const secret = c.info.level !== 'open';
  return (
    <Dialog title={t('msg.report_title')} onClose={onClose}>
      {done ? <p role="status">{t('msg.reported')}</p> : (
        <Form task={task} submit={t('msg.report')} onSubmit={async () => { await core.report(c.id, m.id, reason, share || !secret); setDone(true); }}>
          <Field label={t('msg.report_reason')} value={reason} onChange={setReason} required focus />
          {secret && <Check label={t('msg.report_text')} hint={t('msg.report_hint')} checked={share} onChange={setShare} />}
        </Form>
      )}
    </Dialog>
  );
}
