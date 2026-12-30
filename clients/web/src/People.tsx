import { useEffect, useState } from 'react';
import { t } from './i18n';
import { act, core, get, open } from './relay';
import type { Person, UserInfo } from './types';
import { Dialog, Field, Problem, useTask } from './ui';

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
          <li key={u.user}><button type="button" className="row" onClick={() => pick(u)}><strong>{u.display_name}</strong> <span className="quiet">{short(u.user)}</span>{u.role === 'bot' && <span className="tag">{t('role.bot')}</span>}</button></li>
        ))}
        {typed && !list.some((u) => u.user === typed) && <li><button type="button" className="row" onClick={() => pick({ user: typed, display_name: typed })}>{typed}</button></li>}
      </ul>
    </div>
  );
}

/** `ready` runs before the conversation opens: a dialog has to close first, or it keeps the focus. */
export async function writeTo(users: string[], ready: () => void) {
  const server = get().snapshot?.server.server;
  const id = await act(core.create_channel({
    kind: 'direct', team: null, name: '', topic: '', visibility: 'private', level: 'protected', federated: users.some((u) => !u.endsWith(`:${server}`)), members: users,
  }));
  ready();
  await open(id);
}

export function NewMessage({ onClose }: { onClose: () => void }) {
  const [chosen, setChosen] = useState<{ user: string; display_name: string }[]>([]);
  const task = useTask();
  const start = () => void task.run(async () => { await writeTo(chosen.map((c) => c.user), onClose); });
  return (
    <Dialog title={t('new.title')} onClose={onClose}>
      <PersonPicker label={t('new.who')} hint={t('new.hint')} exclude={[get().snapshot?.me.user ?? '', ...chosen.map((c) => c.user)]} onPick={(u) => setChosen([...chosen, u])} />
      {chosen.length > 0 && (
        <>
          <h3>{t('new.chosen')}</h3>
          <ul className="plain-list chosen">
            {chosen.map((c) => <li key={c.user}>{c.display_name} <button className="plain" aria-label={`${t('common.remove')}: ${c.display_name}`} onClick={() => setChosen(chosen.filter((x) => x !== c))}>{t('common.remove')}</button></li>)}
          </ul>
        </>
      )}
      <Problem text={task.error} />
      <p role="status" className="hint">{task.busy ? t('common.working') : ''}</p>
      <div className="buttons"><button className="primary" disabled={!chosen.length} aria-disabled={task.busy} onClick={start}>{t('new.start')}</button></div>
    </Dialog>
  );
}

export function PersonDialog({ user, name, onClose }: { user: string; name: string; onClose: () => void }) {
  const [p, setP] = useState<Person>();
  const [changed, setChanged] = useState(false);
  const task = useTask();
  const { run } = task;
  useEffect(() => {
    void run(async () => {
      setP(await core.person(user));
      // Ask for the current key once, to notice when it is a different one.
      setChanged(!!get().timeline?.messages.some((m) => m.sender === user && m.state === 'identity_changed'));
    });
  }, [user, run]);
  const change = (f: () => Promise<unknown>) => void run(async () => { await act(f()); setP(await core.person(user)); setChanged(false); });
  return (
    <Dialog title={name} onClose={onClose}>
      <p className="quiet">{user}</p>
      <Problem text={task.error} />
      {changed && (
        <div className="warning">
          <p>{t('person.changed', { name })}</p>
          <button className="danger" onClick={() => change(() => core.accept_new_identity(user))}>{t('person.accept')}</button>
        </div>
      )}
      {p?.safety_number && !changed && (
        <section>
          <h3>{p.verified ? t('person.verified') : t('person.unverified')}</h3>
          <p>{t('person.how', { name })}</p>
          <p className="code" aria-label={t('person.number')} role="group">{p.safety_number}</p>
          {p.verified
            ? <button onClick={() => change(() => core.mark_verified(user, false))}>{t('person.undo')}</button>
            : <button className="primary" onClick={() => change(() => core.mark_verified(user, true))}>{t('person.same')}</button>}
        </section>
      )}
      {p && !p.known && <p>{t('person.no_key', { name })}</p>}
      {user !== get().snapshot?.me.user && <div className="buttons"><button onClick={() => void run(async () => { await writeTo([user], onClose); })}>{t('person.write')}</button></div>}
    </Dialog>
  );
}
