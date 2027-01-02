// People this person does not know yet: requests, notes about them, blocking and reporting.
import { useState } from 'react';
import { Avatar } from './Avatar';
import { dateTime, t } from './i18n';
import { short } from './People';
import { act, core, get, open, useRelay } from './relay';
import type { ContactRequest, Hint, Message, SecurityNote, Warning } from './types';
import { Check, Dialog, Field, Form, Problem, useAsk, useTask } from './ui';

export const hintText = (h: Hint): string => {
  if (h.kind === 'young') return h.days ? t('hint.young', { n: h.days }) : t('hint.new');
  if (h.kind === 'elsewhere') return t('hint.elsewhere', { server: h.server });
  if (h.kind === 'same_name') return t('hint.same_name', { name: h.name, user: short(h.user) });
  return t('hint.first_contact');
};
/** Whether this person, or everybody of their server, is blocked. */
export const isBlocked = (user: string, list = get().snapshot?.blocked ?? []) => list.includes(user) || list.includes(user.slice(user.indexOf(':') + 1));

/** Asks, and then blocks. Says whether it was done. */
export function useBlock() {
  const ask = useAsk();
  return async (who: string, name: string) => {
    if (!await ask(who.startsWith('@') ? t('block.ask', { name }) : t('block.server_ask', { server: who }), t('block.do'))) return false;
    await act(core.block(who, true));
    return true;
  };
}

export function RequestsDialog({ onClose }: { onClose: () => void }) {
  const { snapshot } = useRelay();
  const [note, setNote] = useState('');
  const [tips, setTips] = useState(false);
  // Belongs here: reporting usually blocks as well, and then the entry of the person is gone.
  const [report, setReport] = useState<ContactRequest['request']['by']>();
  const list = snapshot?.requests ?? [];
  return (
    <Dialog title={t('req.title')} onClose={onClose}>
      <p>{list.length ? t('req.text') : t('req.none')}</p>
      <p role="status">{note}</p>
      <ul className="plain-list requests">{list.map((r) => <Request key={r.request.channel} r={r} onDone={onClose} onNote={setNote} onReport={() => setReport(r.request.by)} />)}</ul>
      <button className="link" onClick={() => setTips(true)}>{t('scam.title')}</button>
      {tips && <Scams onClose={() => setTips(false)} />}
      {report && <ReportPerson user={report.user} name={report.display_name} onClose={() => setReport(undefined)} />}
    </Dialog>
  );
}

function Request({ r: { request: q, hints, common }, onDone, onNote, onReport }: { r: ContactRequest; onDone: () => void; onNote: (text: string) => void; onReport: () => void }) {
  const task = useTask();
  const block = useBlock();
  const { user, display_name: name } = q.by;
  const run = (f: () => Promise<unknown>) => () => { if (!task.busy) void task.run(f); };
  const accept = async () => {
    if (!await act(core.accept_request(q.channel))) return onNote(t('req.waiting'));
    onDone();
    await open(q.channel);
  };
  const of = (action: string) => ({ 'aria-label': t('req.of', { action, name }), 'aria-disabled': task.busy });
  return (
    <li className="box">
      <div>
        <div className="with-face">
          <Avatar user={user} name={name} />
          <p className="grow"><strong>{name}</strong> {q.kind === 'direct' ? t('req.write') : t('req.add', { channel: q.name })}<br /><span className="quiet small mono">{user}</span></p>
        </div>
        <ul className="hints">{hints.map((h) => <li key={h.kind} className={h.kind === 'same_name' ? 'warning' : undefined}>{hintText(h)}</li>)}</ul>
        {common.length > 0 && <p className="quiet small">{t('req.common', { channels: common.join(', ') })}</p>}
        {/* Only text: addresses in it do not become links. */}
        {q.intro && <blockquote className="intro">{q.intro}</blockquote>}
        <div className="buttons">
          <button className="primary" {...of(t('req.accept'))} onClick={run(accept)}>{t('req.accept')}</button>
          <button {...of(t('req.decline'))} onClick={run(() => act(core.decline_request(q.channel)))}>{t('req.decline')}</button>
          <button className="plain" {...of(t('block.do'))} onClick={run(() => block(user, name))}>{t('block.do')}</button>
          <button className="plain" {...of(t('msg.report'))} onClick={onReport}>{t('msg.report')}</button>
        </div>
        <p role="status" className="hint">{task.busy ? t('common.working') : ''}</p>
        <Problem text={task.error} />
      </div>
    </li>
  );
}

const MOST = 20;
const NONE: Message[] = [];
/** `messages`: what they wrote, to choose from. The administrators see only what was chosen. */
export function ReportPerson({ user, name, channel, messages = NONE, onClose }: { user: string; name: string; channel?: string | undefined; messages?: Message[]; onClose: () => void }) {
  const [reason, setReason] = useState('');
  const [chosen, setChosen] = useState<string[]>([]);
  const [too, setToo] = useState(!isBlocked(user));
  const [done, setDone] = useState(false);
  const task = useTask();
  const send = async () => {
    await core.report_person(user, chosen.length ? channel : undefined, chosen, reason);
    setDone(true);
    if (too && !isBlocked(user)) await act(core.block(user, true));
  };
  return (
    <Dialog title={t('report.title', { name })} onClose={onClose}>
      {done ? <><p role="status">{t('msg.reported')}</p><Problem text={task.error} /></> : (
        <Form look="stick" task={task} submit={t('msg.report')} onSubmit={send}>
          <Field label={t('msg.report_reason')} value={reason} onChange={setReason} required focus />
          {messages.length > 0 && (
            <fieldset className="choice">
              <legend>{t('report.messages')}</legend>
              <p className="hint">{t('report.messages_hint')}</p>
              {messages.slice(-MOST).map((m) => (
                <Check key={m.id} label={m.body.slice(0, 200) || m.attachments.map((a) => a.name).join(', ')} hint={dateTime(m.at)} checked={chosen.includes(m.id)} onChange={(on) => setChosen(on ? [...chosen, m.id] : chosen.filter((x) => x !== m.id))} />
              ))}
            </fieldset>
          )}
          {!isBlocked(user) && <Check label={t('report.block', { name })} checked={too} onChange={setToo} />}
        </Form>
      )}
    </Dialog>
  );
}

/** How to recognise people who want to cheat. */
export function Scams({ onClose }: { onClose: () => void }) {
  return (
    <Dialog title={t('scam.title')} onClose={onClose}>
      <p>{t('scam.intro')}</p>
      <ul>{[1, 2, 3, 4, 5].map((n) => <li key={n}>{t(`scam.${n}`)}</li>)}</ul>
      <h3>{t('scam.help')}</h3>
      <p>{t('scam.help_text')}</p>
    </Dialog>
  );
}
/** Under a message of somebody new that looks like a typical trick. Found on this device. */
export function Warnings({ list }: { list: Warning[] }) {
  const [tips, setTips] = useState(false);
  if (!list.length) return null;
  return (
    <div className="warning">
      {list.map((w) => <p key={w}>{t(`warn.${w}`)}</p>)}
      <button className="link" onClick={() => setTips(true)}>{t('scam.title')}</button>
      {tips && <Scams onClose={() => setTips(false)} />}
    </div>
  );
}

/** What somebody changed about the account on another device, until the person has seen it. */
export function Notes({ list, onSecurity }: { list: SecurityNote[]; onSecurity: () => void }) {
  const task = useTask();
  const [alarm, setAlarm] = useState(false);
  if (!list.length && !alarm) return null;
  const seen = (n: SecurityNote) => () => { if (!task.busy) void task.run(() => act(core.note_seen(n.id))); };
  return (
    <section className="notes" aria-label={t('note.title')}>
      {list.map((n) => (
        <div key={n.id} className="warning">
          <p><strong>{t(`note.${n.kind}`, { detail: n.detail })}</strong><br /><span className="quiet small">{dateTime(n.at)}</span></p>
          <div className="buttons">
            <button onClick={seen(n)}>{t('note.mine')}</button>
            <button onClick={() => { setAlarm(true); seen(n)(); }}>{t('note.other')}</button>
          </div>
        </div>
      ))}
      {alarm && <div className="warning" role="alert"><p>{t('note.help')}</p><button className="danger" onClick={() => { setAlarm(false); onSecurity(); }}>{t('set.security')}</button></div>}
      <Problem text={task.error} />
    </section>
  );
}
