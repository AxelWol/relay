import { useCallback, useEffect, useRef, useState } from 'react';
import { t, when } from './i18n';
import { act, core, open, useRelay } from './relay';
import { Place } from './Arrange';
import { Avatar } from './Avatar';
import { FaceButton } from './Cards';
import { GroupAccess, More, usePages } from './Lists';
import { often } from './Settings';
import { type ChannelView, isChat, type Member, type Notify, type Role } from './types';
import { Check, CloseButton, Copy, Field, Form, IconButton, LevelText, Problem, Select, useAsk, useChoices, useTask } from './ui';
import { AddPeople, PersonPicker, short } from './People';

export function Details({ c, onClose, onPerson }: { c: ChannelView; onClose: () => void; onPerson: (user: string, name: string) => void }) {
  const { snapshot } = useRelay();
  const task = useTask();
  const ask = useAsk();
  const head = useRef<HTMLHeadingElement>(null);
  const pane = useRef<HTMLElement>(null);
  const close = useRef(onClose);
  useEffect(() => {
    head.current?.focus();
    const p = pane.current;
    const key = (e: KeyboardEvent) => { if (e.key === 'Escape') close.current(); };
    p?.addEventListener('keydown', key);
    return () => p?.removeEventListener('keydown', key);
  }, []);
  const me = snapshot?.me.user ?? '';
  const [q, setQ] = useState('');
  const [many, setMany] = useState(50);
  // Of large channels, this device knows only a part of the people.
  const large = c.info.member_count > c.info.members.length;
  const paged = usePages<Member>(large ? `/v1/channels/${c.id}/members` : undefined, { q });
  const word = q.trim().toLowerCase();
  const known = c.info.members.filter((m) => !word || m.display_name.toLowerCase().includes(word) || m.user.includes(word));
  const list = large ? paged : { ...paged, items: known.slice(0, many), total: known.length, loaded: true, more: async () => setMany(many + 50) };
  const channel = !isChat(c);
  const [adding, setAdding] = useState(false);
  const change = (f: () => Promise<unknown>) => task.run(async () => { await act(f()); if (large) await paged.reload(); });
  return (
    <aside ref={pane} className="details" aria-label={t('details.title')}>
      <header><h2 ref={head} tabIndex={-1} className="grow">{t('details.title')}</h2><CloseButton onClick={onClose} /></header>
      <p><LevelText level={c.info.level} /></p>
      <p>{t(`level.${c.info.level}_text`)}</p>
      {c.info.keys_stay && <p>{t('details.keys_stay')}</p>}
      {c.other_servers.length > 0 && <p>{t('details.servers', { servers: c.other_servers.join(', ') })}</p>}
      <h3>{t('details.people')} ({c.info.member_count})</h3>
      {c.info.member_count > 20 && <Field label={t('details.find')} value={q} onChange={(v) => { setQ(v); setMany(50); }} />}
      <Problem text={task.error ?? (large ? paged.error : undefined)} />
      <ul className="plain-list">
        {list.items.map((m) => (
          <li key={m.user} className="row">
            <FaceButton onClick={() => onPerson(m.user, m.display_name)}><Avatar user={m.user} name={m.display_name} avatar={m.avatar} /></FaceButton>
            <button className="link grow" onClick={() => onPerson(m.user, m.display_name)}>{m.display_name}{m.user === me && ` (${t('common.you')})`}<br /><span className="quiet small">{short(m.user)}</span></button>
            {m.bot && <span className="tag">{t('role.bot')}</span>}{m.guest && <span className="tag">{t('role.guest')}</span>}
            {channel && (c.can.settings && m.user !== me
              ? <Select hideLabel label={t('details.role', { name: m.display_name })} value={m.role} options={(['reader', 'member', 'admin'] as const).map((r) => [r, t(`role.${r}`)])} onChange={(r) => void change(() => core.set_role(c.id, m.user, r as Role))} />
              : <span className="small">{t(`role.${m.role}`)}</span>)}
            {c.can.remove && m.user !== me && (
              <IconButton icon="close" label={t('details.remove', { name: m.display_name })} onClick={async () => { if (await ask(t('details.remove_ask', { name: m.display_name }), t('common.remove'))) void change(() => core.remove_member(c.id, m.user)); }} />
            )}
          </li>
        ))}
      </ul>
      {!!c.info.invited?.length && (
        <ul className="plain-list">{c.info.invited.map((i) => (
          <li key={i.user} className="row">
            <span className="grow">{i.display_name}<br /><span className="quiet small">{short(i.user)}</span></span><span className="tag">{t('req.asked')}</span>
            {c.can.remove && <IconButton icon="close" label={t('details.remove', { name: i.display_name })} onClick={() => void change(() => core.remove_member(c.id, i.user))} />}
          </li>
        ))}</ul>
      )}
      {c.info.member_count > 20 && <More list={list} />}
      {c.can.add && !channel && <button onClick={() => setAdding(true)}>{t('add.title')} …</button>}
      {adding && <AddPeople c={c} onClose={() => setAdding(false)} />}
      {c.can.add && channel && <PersonPicker label={t('details.add')} hint={c.info.federated ? t('new.hint') : undefined} exclude={list.items.map((m) => m.user)} onPick={(u) => void change(() => core.add_member(c.id, u.user, 'member'))} />}
      <p role="status" className="hint">{task.busy ? t('common.working') : ''}</p>
      {channel && c.info.hub === snapshot?.server.server && ['member', 'admin'].includes(snapshot.me.role) && <GroupAccess kind="channels" id={c.id} admin={c.can.settings} onChange={paged.reload} />}
      <Place c={c} />
      <div className="box more-box">
        <Notices c={c} />
        {c.info.level !== 'open' && <Compare key={`${c.id}`} c={c} />}
        {c.can.settings && <Edit c={c} />}
        {c.can.settings && c.info.level === 'open' && <Webhook c={c} />}
      </div>
      {channel && <button onClick={async () => { if (await ask(t('details.leave_ask'), t('details.leave'))) void task.run(async () => { await core.remove_member(c.id, me); await open(undefined); await act(Promise.resolve()); }); }}>{t('details.leave')}</button>}
    </aside>
  );
}

/** A number that is the same for everybody who sees the same conversation. */
function Compare({ c }: { c: ChannelView }) {
  const { timeline } = useRelay();
  const [open, setOpen] = useState(false);
  const [now, setNow] = useState<{ number: string; at: string } | null>();
  // Follows the conversation while it is open.
  useEffect(() => { if (open) void core.comparison(c.id).then(setNow, () => setNow(null)); }, [open, c.id, timeline]);
  return (
    <details onToggle={(e) => setOpen(e.currentTarget.open)}>
      <summary>{t('details.compare')}</summary>
      <p>{t('details.compare_text')}</p>
      {now && <><p className="code" role="group" aria-label={t('details.compare_number')}>{now.number}</p><p className="hint">{t('details.compare_at', { time: when(now.at) })}</p></>}
    </details>
  );
}

function Notices({ c }: { c: ChannelView }) {
  const { snapshot } = useRelay();
  const { now: n, change, error } = useChoices(c.notify, (v) => act(core.api('PUT', `/v1/channels/${c.id}/notify`, v)));
  const options: [string, string][] = [['', t('notify.default')], ...often()];
  return (
    <details>
      <summary>{t('details.notify')}</summary>
      <Select label={t('set.notice_app')} value={n.app ?? ''} options={options} onChange={(v) => change({ app: (v || null) as Notify | null })} />
      {snapshot?.server.email_notices && <Select label={t('set.notice_mail')} value={n.mail ?? ''} options={options} onChange={(v) => change({ mail: (v || null) as Notify | null })} />}
      <Problem text={error} />
    </details>
  );
}

function Edit({ c }: { c: ChannelView }) {
  const [name, setName] = useState(c.info.name);
  const [topic, setTopic] = useState(c.info.topic);
  const [keep, setKeep] = useState(String(c.info.retention_days ?? ''));
  const [fresh, setFresh] = useState(c.info.newcomers);
  const [fed, setFed] = useState(c.info.federated);
  const [saved, setSaved] = useState(false);
  const canFed = c.info.level !== 'confidential' && c.info.visibility !== 'team';
  const open = c.info.visibility === 'public' && c.info.level === 'open';
  const task = useTask();
  const days = [...new Set(['30', '90', '365', '3650', String(c.info.retention_days ?? '30')])];
  return (
    <details>
      <summary>{t('details.edit')}</summary>
      <Form task={task} submit={t('common.save')} saved={saved} onSubmit={async () => { setSaved(false); await act(core.update_channel(c.id, { name, topic, retention_days: keep ? Number(keep) : null, ...(open && { newcomers: fresh }), ...(canFed && { federated: fed }) })); setSaved(true); }}>
        <Field label={t('channel.name')} value={name} onChange={setName} required />
        <Field label={t('channel.topic')} value={topic} onChange={setTopic} optional />
        <Select label={t('details.keep')} value={keep} onChange={setKeep} options={[['', t('details.forever')], ...days.map((d): [string, string] => [d, t('details.days', { n: d })])]} />
        {open && <Check label={t('channel.newcomers')} hint={t('channel.newcomers_hint')} checked={fresh} onChange={setFresh} />}
        {canFed && <Check label={t('channel.federated')} hint={t('channel.federated_hint')} checked={fed} onChange={setFed} />}
      </Form>
      <button onClick={() => void task.run(() => act(core.update_channel(c.id, { archived: !c.info.archived })))}>{c.info.archived ? t('details.unarchive') : t('details.archive')}</button>
    </details>
  );
}

function Webhook({ c }: { c: ChannelView }) {
  const [name, setName] = useState('');
  const [path, setPath] = useState<string>();
  const [hooks, setHooks] = useState<{ id: string; name: string }[]>([]);
  const task = useTask();
  const ask = useAsk();
  const url = `/v1/channels/${c.id}/webhooks`;
  const load = useCallback(() => core.api('GET', url, null).then((h) => setHooks(h as typeof hooks), () => {}), [url]);
  useEffect(() => void load(), [load]);
  return (
    <details>
      <summary>{t('details.webhook')}</summary>
      <p>{t('details.webhook_text')}</p>
      {hooks.length > 0 && <ul className="plain-list" aria-label={t('details.webhooks')}>
        {hooks.map((h) => (
          <li key={h.id} className="row">
            <span className="grow">{h.name}</span>
            <IconButton icon="close" label={t('details.remove', { name: h.name })} onClick={async () => { if (await ask(t('details.webhook_ask', { name: h.name }), t('common.remove'))) void task.run(async () => { await core.api('DELETE', `${url}/${h.id}`, {}); await load(); }); }} />
          </li>
        ))}
      </ul>}
      {path ? <><p>{t('details.webhook_done')}</p><p className="code">{path}</p><Copy text={path} /></> : (
        <Form task={task} submit={t('details.webhook')} onSubmit={async () => { const r = await core.api('POST', url, { name }) as { path: string }; setPath(location.origin + r.path); await load(); }}>
          <Field label={t('details.webhook_name')} value={name} onChange={setName} required />
        </Form>
      )}
    </details>
  );
}
