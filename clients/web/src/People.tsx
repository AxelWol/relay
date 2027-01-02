import { useEffect, useState } from 'react';
import { t } from './i18n';
import { act, core, get, open, useRelay } from './relay';
import { Avatar } from './Avatar';
import { isBlocked, ReportPerson, useBlock } from './Requests';
import { CardOf } from './Cards';
import type { ChannelView, Person, UserInfo } from './types';
import { Choice, Dialog, Field, Form, Group, IconButton, Line, LongField, Problem, useTask } from './ui';

/** Address as people type it: short for the own server. */
export const short = (user: string) => { const s = `:${get().snapshot?.server.server ?? ''}`; return user.endsWith(s) ? user.slice(0, -s.length) : user; };
/** `kim`, `@kim` or `@kim:chat.example.org` as a full address. */
export function address(text: string, server: string): string | undefined {
  const m = /^@?([a-z0-9][a-z0-9._-]{1,31})(?::([a-z0-9.-]+(?::\d+)?))?$/.exec(text.trim().toLowerCase());
  return m ? `@${m[1]}:${m[2] ?? server}` : undefined;
}

const NOBODY: string[] = [];
export function PersonPicker({ onPick, exclude = NOBODY, label, hint }: { onPick: (u: { user: string; display_name: string }) => void; exclude?: string[]; label: string; hint?: string }) {
  const [q, setQ] = useState('');
  const [found, setFound] = useState<UserInfo[]>([]);
  const snap = get().snapshot;
  useEffect(() => {
    const text = q.trim().replace(/^@/, '');
    let old = false;
    const timer = setTimeout(async () => {
      if (!text) { setFound([]); return; }
      const r = await core.api('GET', `/v1/users?q=${encodeURIComponent(text)}`, undefined).catch(() => []) as UserInfo[];
      if (!old) setFound(r);
    }, 200);
    return () => { old = true; clearTimeout(timer); };
  }, [q]);
  const list = found.filter((u) => !exclude.includes(u.user)).slice(0, 8);
  const typed = q.includes(':') ? address(q, snap?.server.server ?? '') : undefined;
  const pick = (u: { user: string; display_name: string }) => { onPick(u); setQ(''); setFound([]); };
  return (
    <div>
      <Field label={label} hint={hint} value={q} onChange={setQ} focus />
      <p role="status" className="hint">{q.trim() && !list.length && !typed ? t('common.none') : ''}</p>
      <ul className="plain-list">
        {list.map((u) => (
          <li key={u.user}><button type="button" className="row" onClick={() => pick(u)}><Avatar user={u.user} name={u.display_name} avatar={u.avatar} size="small" /><strong>{u.display_name}</strong> <span className="quiet">{short(u.user)}</span>{u.role === 'bot' && <span className="tag">{t('role.bot')}</span>}</button></li>
        ))}
        {typed && !list.some((u) => u.user === typed) && <li><button type="button" className="row" onClick={() => pick({ user: typed, display_name: typed })}>{typed}</button></li>}
      </ul>
    </div>
  );
}

/** `ready` runs before the conversation opens: a dialog has to close first, or it keeps the focus. */
export async function writeTo(users: string[], ready: () => void, intro = '') {
  const server = get().snapshot?.server.server;
  const id = await act(core.create_channel({
    kind: 'direct', team: null, name: '', topic: '', visibility: 'private', level: 'protected', federated: users.some((u) => !u.endsWith(`:${server}`)), members: users, intro,
  }));
  ready();
  await open(id);
}

/** Whether both are in something together. Everybody else may get a request first. */
export const met = (user: string) => !!get().snapshot?.channels.some((c) => c.info.visibility !== 'public' && c.info.members.some((m) => m.user === user));
const MAX_INTRO = 200;
function Intro({ value, onChange }: { value: string; onChange: (v: string) => void }) {
  return <LongField label={t('new.intro')} hint={t('new.intro_hint')} value={value} onChange={onChange} max={MAX_INTRO} optional />;
}
/** Starts a conversation with one person, and lets somebody unknown introduce themselves. */
function Write({ user, ready }: { user: string; ready: () => void }) {
  const [open, setOpen] = useState(false);
  const [intro, setIntro] = useState('');
  const task = useTask();
  const go = () => writeTo([user], ready, intro.trim());
  if (!open) return <><div className="buttons"><button className="primary" aria-disabled={task.busy} onClick={() => { if (!met(user)) setOpen(true); else if (!task.busy) void task.run(go); }}>{t('person.write')}</button></div><Problem text={task.error} /></>;
  return <Form task={task} submit={t('new.start')} onSubmit={go}><Intro value={intro} onChange={setIntro} /></Form>;
}

type Someone = { user: string; display_name: string };
function Chosen({ list, onChange }: { list: Someone[]; onChange: (l: Someone[]) => void }) {
  if (!list.length) return null;
  return (
    <>
      <h3>{t('new.chosen')}</h3>
      <ul className="plain-list chosen">
        {list.map((c) => <li key={c.user}>{c.display_name} <IconButton icon="close" label={`${t('common.remove')}: ${c.display_name}`} onClick={() => onChange(list.filter((x) => x !== c))} /></li>)}
      </ul>
    </>
  );
}

const MAX_DIRECT = 10;
export function AddPeople({ c, onClose }: { c: ChannelView; onClose: () => void }) {
  const [chosen, setChosen] = useState<Someone[]>([]);
  const [how, setHow] = useState<'new' | 'here'>('new');
  const task = useTask();
  const direct = c.info.kind === 'direct';
  const me = get().snapshot;
  const have = c.info.members.map((m) => m.user);
  const fits = have.length + chosen.length <= MAX_DIRECT && (c.info.federated || chosen.every((u) => u.user.endsWith(`:${me?.server.server}`)));
  const fresh = direct && (how === 'new' || !fits);
  const go = () => void task.run(async () => {
    if (fresh) return writeTo([...have.filter((u) => u !== me?.me.user), ...chosen.map((u) => u.user)], onClose);
    await act(core.add_members(c.id, chosen.map((u) => u.user), 'member'));
    onClose();
  });
  return (
    <Dialog title={t('add.title')} onClose={onClose}>
      <PersonPicker label={t('add.who')} {...((direct || c.info.federated) && { hint: t('new.hint') })} exclude={[...have, ...chosen.map((u) => u.user)]} onPick={(u) => setChosen([...chosen, u])} />
      <Chosen list={chosen} onChange={setChosen} />
      {direct && fits && <Choice label={t('add.how')} value={how} onChange={setHow} options={[{ value: 'new', label: t('add.new'), text: t('add.new_text') }, { value: 'here', label: t('add.here'), text: t(c.info.level === 'confidential' ? 'add.after' : 'add.here_text') }]} />}
      {direct && !fits && <p>{t('add.not_here')}</p>}
      {!direct && <p className="hint">{t(c.info.level === 'confidential' ? 'add.after' : 'add.before')}</p>}
      <Problem text={task.error} />
      <p role="status" className="hint">{task.busy ? t('common.working') : ''}</p>
      <div className="buttons"><button className="primary" disabled={!chosen.length} aria-disabled={task.busy} onClick={() => { if (!task.busy) go(); }}>{fresh ? t('new.start') : t('add.submit', { n: chosen.length })}</button></div>
    </Dialog>
  );
}

export function NewMessage({ onClose }: { onClose: () => void }) {
  const [chosen, setChosen] = useState<Someone[]>([]);
  const [intro, setIntro] = useState('');
  const task = useTask();
  const start = () => void task.run(async () => { await writeTo(chosen.map((c) => c.user), onClose, intro.trim()); });
  return (
    <Dialog title={t('new.title')} onClose={onClose}>
      <PersonPicker label={t('new.who')} hint={t('new.hint')} exclude={[get().snapshot?.me.user ?? '', ...chosen.map((c) => c.user)]} onPick={(u) => setChosen([...chosen, u])} />
      <Chosen list={chosen} onChange={setChosen} />
      {chosen.some((c) => !met(c.user)) && <Intro value={intro} onChange={setIntro} />}
      <Problem text={task.error} />
      <p role="status" className="hint">{task.busy ? t('common.working') : ''}</p>
      <div className="buttons"><button className="primary" disabled={!chosen.length} aria-disabled={task.busy} onClick={start}>{t('new.start')}</button></div>
    </Dialog>
  );
}

export function PersonDialog({ user, name, onClose }: { user: string; name: string; onClose: () => void }) {
  const [p, setP] = useState<Person>();
  const [changed, setChanged] = useState(false);
  const [report, setReport] = useState(false);
  const block = useBlock();
  const { snapshot, current, timeline } = useRelay();
  const server = user.slice(user.indexOf(':') + 1);
  const stranger = server !== snapshot?.server.server;
  const off = isBlocked(user, snapshot?.blocked);
  const task = useTask();
  const { run } = task;
  // The bot has no account and no keys.
  const bot = user === `@welcome-bot:${get().snapshot?.server.server}`;
  useEffect(() => {
    if (!bot) void run(async () => {
      setP(await core.person(user));
      // Ask for the current key once, to notice when it is a different one.
      setChanged(!!get().timeline?.messages.some((m) => m.sender === user && m.state === 'identity_changed') || !!get().snapshot?.channels.some((c) => c.changed.includes(user)));
    });
  }, [user, run, bot]);
  const avatar = get().snapshot?.channels.flatMap((c) => c.info.members).find((m) => m.user === user)?.avatar ?? (user === get().snapshot?.me.user ? get().snapshot?.me.avatar : undefined);
  const change = (f: () => Promise<unknown>) => void run(async () => { await act(f()); setP(await core.person(user)); setChanged(false); });
  return (
    <Dialog title={name} onClose={onClose}>
      <div className="with-face">
        <Avatar user={user} name={name} avatar={avatar} size="large" />
        <div className="grow">
          <p className="quiet mono">{user}</p>
          {bot && <p>{t('person.bot', { name })}</p>}
          {!bot && user !== get().snapshot?.me.user && !off && <Write user={user} ready={onClose} />}
        </div>
      </div>
      {!bot && <CardOf user={user} name={name} />}
      <Problem text={task.error} />
      {changed && (
        <div className="warning">
          <p>{t('person.changed', { name })}</p>
          <button className="danger" onClick={() => change(() => core.accept_new_identity(user))}>{t('person.accept')}</button>
        </div>
      )}
      {p?.safety_number && !changed && (
        <Group top title={p.verified ? t('person.verified') : t('person.unverified')}>
          <div>
            <p>{t('person.how', { name })}</p>
            <p className="code" aria-label={t('person.number')} role="group">{p.safety_number}</p>
            {p.verified
              ? <button onClick={() => change(() => core.mark_verified(user, false))}>{t('person.undo')}</button>
              : <button onClick={() => change(() => core.mark_verified(user, true))}>{t('person.same')}</button>}
          </div>
        </Group>
      )}
      {p && !p.known && <p>{t('person.no_key', { name })}</p>}
      {!bot && user !== snapshot?.me.user && (
        <Group top>
          <Line text={off ? t('block.now', { name }) : t('priv.blocked_text')} action={<>
            <button aria-disabled={task.busy} onClick={() => { if (!task.busy) void run(() => (off ? act(core.block(snapshot?.blocked.includes(user) ? user : server, false)) : block(user, name))); }}>{t(off ? 'block.undo' : 'block.do')}</button>
            <button onClick={() => setReport(true)}>{t('msg.report')}</button>
          </>}>
            {stranger && !off && <button className="link" onClick={() => void run(() => block(server, server))}>{t('block.server', { server })}</button>}
          </Line>
        </Group>
      )}
      {report && <ReportPerson user={user} name={name} channel={current} messages={timeline?.messages.filter((m) => m.sender === user && m.state === 'ok' && !m.system) ?? []} onClose={() => setReport(false)} />}
    </Dialog>
  );
}
