import { memo, useEffect, useRef, useState } from 'react';
import { errorText, size, t, time } from './i18n';
import { act, core } from './relay';
import { type Attachment, type ChannelView, INLINE, type Message, type Span } from './types';
import { Dialog, Field, Form, Check, Problem, useAsk, useTask } from './ui';
import { short } from './People';

export function Text({ spans }: { spans: Span[] }) {
  return spans.map((s, i) => {
    switch (s.style) {
      case 'bold': return <strong key={i}>{s.text}</strong>;
      case 'italic': return <em key={i}>{s.text}</em>;
      case 'code': return <code key={i}>{s.text}</code>;
      case 'code_block': return <pre key={i} tabIndex={0}><code>{s.text}</code></pre>;
      case 'mention': return <span key={i} className="mention">{s.text}</span>;
      case 'link': return <a key={i} href={s.text} target="_blank" rel="noopener noreferrer nofollow">{s.text}</a>;
      default: return <span key={i}>{s.text}</span>;
    }
  });
}

const AUTO = 10_000_000;
function File({ channel, a }: { channel: string; a: Attachment }) {
  const [url, setUrl] = useState<string>();
  const [problem, setProblem] = useState<string>();
  const inline = INLINE.has(a.mime);
  const [kind] = a.mime.split('/');
  const auto = inline && kind === 'image' && a.size < AUTO;
  const load = async () => {
    try {
      const data = await core.download(channel, a);
      // Types that could carry scripts never get their real type, so they cannot run here.
      return URL.createObjectURL(new Blob([data as Uint8Array<ArrayBuffer>], { type: inline ? a.mime : 'application/octet-stream' }));
    } catch (e) {
      setProblem(errorText(e));
      return undefined;
    }
  };
  const loader = useRef(load);
  useEffect(() => {
    if (!auto) return;
    let mine: string | undefined;
    let gone = false;
    void loader.current().then((u) => { mine = u; if (gone && u) URL.revokeObjectURL(u); else setUrl(u); });
    return () => { gone = true; if (mine) URL.revokeObjectURL(mine); };
  }, [auto]);
  const save = async () => {
    const u = url ?? await load();
    if (!u) return;
    const link = document.createElement('a');
    link.href = u;
    link.download = a.name;
    link.click();
    if (!url) setTimeout(() => URL.revokeObjectURL(u), 60_000);
  };
  const about = { name: a.name, size: size(a.size) };
  const alt = a.alt || t('file.no_alt', { name: a.name });
  return (
    <figure className="file">
      {url && kind === 'image' && <img src={url} alt={alt} />}
      {/* The sender's description stands in for captions, which nobody writes for a chat video. */}
      {/* oxlint-disable-next-line jsx-a11y/media-has-caption */}
      {url && kind === 'video' && <video src={url} controls aria-label={alt} />}
      {/* oxlint-disable-next-line jsx-a11y/media-has-caption */}
      {url && kind === 'audio' && <audio src={url} controls aria-label={alt} />}
      {url && kind !== 'image' && a.alt && <figcaption>{a.alt}</figcaption>}
      <div className="buttons">
        {inline && !url && <button onClick={async () => setUrl(await load())}>{t('file.open', about)}</button>}
        <button className="plain" onClick={() => void save()}>{t('file.save', about)}</button>
      </div>
      <Problem text={problem} />
    </figure>
  );
}

const QUICK = ['👍', '❤️', '😄', '🎉', '👀', '✅'];
export interface Row { c: ChannelView; m: Message; head: boolean; answer?: Message | undefined; onReply: (m: Message) => void; onEdit: (m: Message) => void; onPerson: (user: string, name: string) => void; onJump: (id: string) => void }

export const MessageRow = memo(function MessageRow({ c, m, head, answer, onReply, onEdit, onPerson, onJump }: Row) {
  const [open, setOpen] = useState(false);
  const [report, setReport] = useState(false);
  const task = useTask();
  const ask = useAsk();
  const by = m.sender_name;
  if (m.system) {
    const s = m.system;
    const vars = { by, user: 'user' in s ? s.user : '', role: 'role' in s ? t(`role.${s.role}`) : '' };
    return <li id={`m-${m.id}`} className="system">{t(`sys.${s.kind}`, vars)} <time dateTime={m.at}>{time(m.at)}</time></li>;
  }
  const readable = m.state === 'ok' || m.state === 'identity_changed';
  const react = (emoji: string, remove: boolean) => void task.run(async () => { await act(core.send(c.id, { type: 'reaction', target: m.id, emoji, remove })); setOpen(false); });
  const names = (users: string[]) => users.map((u) => c.info.members.find((x) => x.user === u)?.display_name ?? short(u)).join(', ');
  const status = { deleted: 'msg.deleted', no_key: 'msg.no_key', forged: 'msg.forged' }[m.state as string];
  return (
    <li id={`m-${m.id}`} className={`message${m.mentions_me ? ' for-me' : ''}${head ? ' head' : ''}`} tabIndex={-1}>
      {head
        ? (
          <p className="by">
            <button className="name" onClick={() => onPerson(m.sender, by)} title={m.sender}>{m.via ?? by}</button>
            {m.via && <span className="tag">{t('msg.via', { name: by === m.sender ? short(m.sender) : by })}</span>}
            {m.bot && <span className="tag">{t('msg.bot')}</span>}
            <time dateTime={m.at}>{time(m.at)}</time>
          </p>
        )
        : <span className="sr">{by}, {time(m.at)}</span>}
      {m.state === 'identity_changed' && <p className="warning">{t('msg.identity', { name: by })} <button onClick={() => onPerson(m.sender, by)}>{t('msg.check')}</button></p>}
      {m.reply_to && readable && (
        <button className="quote" onClick={() => onJump(m.reply_to ?? '')}>{answer ? <><strong>{answer.sender_name}</strong> {answer.body.slice(0, 120) || t('msg.file')}</> : t('msg.reply_gone')}</button>
      )}
      {status ? <p className="quiet"><em>{t(status)}</em></p> : m.body && <div className="body"><Text spans={m.spans} />{m.edited && <span className="quiet small"> ({t('msg.edited')})</span>}</div>}
      {readable && m.attachments.map((a) => <File key={a.blob} channel={c.id} a={a} />)}
      {m.reactions.length > 0 && (
        <ul className="reactions">
          {m.reactions.map((r) => (
            <li key={r.emoji}><button aria-pressed={r.mine} aria-label={t('msg.reaction', { n: r.users.length, emoji: r.emoji, names: names(r.users) })} title={names(r.users)} onClick={() => react(r.emoji, r.mine)}>{r.emoji} {r.users.length}</button></li>
          ))}
        </ul>
      )}
      {readable && (
        <div className="actions">
          <button className="plain toggle" aria-expanded={open} aria-label={t('msg.actions', { name: by })} onClick={() => setOpen(!open)}>•••</button>
          {open && (
            <div className="buttons" role="group" aria-label={t('msg.actions', { name: by })}>
              {c.can.post && QUICK.map((e) => <button key={e} aria-label={t('msg.react', { emoji: e })} onClick={() => react(e, m.reactions.some((r) => r.emoji === e && r.mine))}>{e}</button>)}
              {c.can.post && <button onClick={() => { setOpen(false); onReply(m); }}>{t('msg.reply')}</button>}
              {m.mine && c.can.post && <button onClick={() => { setOpen(false); onEdit(m); }}>{t('msg.edit')}</button>}
              {(m.mine || c.can.moderate) && <button onClick={async () => { if (await ask(t('msg.delete_ask'), t('msg.delete'))) void task.run(() => act(core.delete(c.id, m.id))); }}>{t('msg.delete')}</button>}
              {!m.mine && <button onClick={() => setReport(true)}>{t('msg.report')}</button>}
            </div>
          )}
        </div>
      )}
      <Problem text={task.error} />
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
