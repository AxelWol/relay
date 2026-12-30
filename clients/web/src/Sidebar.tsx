import { useEffect, useState } from 'react';
import { t } from './i18n';
import { act, core, open, useRelay } from './relay';
import type { ChannelInfo, ChannelView, Level, Member, TeamInfo, Visibility } from './types';
import { Check, Choice, Dialog, Field, Form, LevelIcon, Problem, Select, useAsk, useTask } from './ui';
import { NewMessage, PersonPicker, short } from './People';
import { Admin } from './Admin';
import { GroupAccess, More, usePages } from './Lists';
import { SearchDialog } from './Search';
import { Settings } from './Settings';

type Open = 'admin' | 'message' | 'channel' | 'discover' | 'teams' | 'search' | 'settings';

export function useTeams() {
  const [teams, setTeams] = useState<TeamInfo[]>([]);
  const load = () => core.api('GET', '/v1/teams', undefined).then((v) => setTeams(v as TeamInfo[]), () => {});
  useEffect(() => { void load(); }, []);
  return { teams, load };
}

function Entry({ c, current }: { c: ChannelView; current: boolean }) {
  return (
    <li>
      <button className="entry" aria-current={current ? 'page' : undefined} onClick={() => void open(c.id)}>
        {c.info.kind === 'channel' && <LevelIcon level={c.info.level} />}
        <span className="grow">
          {c.title}
          {c.info.kind === 'channel' && <span className="sr">, {t(`level.${c.info.level}`)}</span>}
          {c.typing.length > 0 && <span className="quiet small"> …</span>}
        </span>
        {c.unread > 0 && (
          <span className={c.mentions ? 'badge strong' : 'badge'}>
            <span aria-hidden="true">{c.mentions > 0 && '@'}{c.unread}</span>
            <span className="sr">, {t('side.unread', { n: c.unread })}{c.mentions > 0 && `, ${t('side.mentioned')}`}</span>
          </span>
        )}
      </button>
    </li>
  );
}

export function Sidebar() {
  const { snapshot, current, me } = useRelay();
  const [dialog, setDialog] = useState<Open>();
  const { teams, load } = useTeams();
  const close = () => { setDialog(undefined); void load(); };
  useEffect(() => {
    // Ctrl+K is the search shortcut people know from other chat programs.
    const key = (e: KeyboardEvent) => { if ((e.ctrlKey || e.metaKey) && e.key === 'k') { e.preventDefault(); setDialog('search'); } };
    addEventListener('keydown', key);
    return () => removeEventListener('keydown', key);
  }, []);
  if (!snapshot) return null;
  const direct = snapshot.channels.filter((c) => c.info.kind === 'direct');
  const channels = snapshot.channels.filter((c) => c.info.kind === 'channel');
  const groups: [string, ChannelView[]][] = [
    ...teams.map((x): [string, ChannelView[]] => [x.name, channels.filter((c) => c.info.team === x.id)]),
    [t('side.channels'), channels.filter((c) => !teams.some((x) => x.id === c.info.team))],
    [t('side.direct'), direct],
  ];
  const admin = snapshot.me.role === 'admin';
  const newcomer = snapshot.me.role === 'newcomer';
  const may = snapshot.me.role === 'member' || admin;
  return (
    <nav className="side" aria-label={t('side.label')}>
      <header>
        <img src="/icon.svg" alt="" width="28" height="28" />
        <span className="grow"><strong>{snapshot.server.display_name}</strong></span>
        <button className="plain" aria-keyshortcuts="Control+K" onClick={() => setDialog('search')}>{t('side.search')}</button>
      </header>
      {may && <button className="primary new" onClick={() => setDialog('message')}>{t('side.new_message')}</button>}
      <div className="lists">
        {newcomer && <p className="hint">{t('side.newcomer')}</p>}
        {!newcomer && !snapshot.channels.length && <p>{t('side.empty')}</p>}
        {groups.filter((g) => g[1].length).map(([name, list]) => (
          <section key={name}>
            <h2>{name}</h2>
            <ul>{list.map((c) => <Entry key={c.id} c={c} current={c.id === current} />)}</ul>
          </section>
        ))}
        {(may || newcomer) && (
          <ul className="more">
            {may && (admin || !snapshot.server.channels_by_admins) && <li><button className="link" onClick={() => setDialog('channel')}>{t('side.new_channel')}</button></li>}
            <li><button className="link" onClick={() => setDialog('discover')}>{t('side.discover')}</button></li>
            {may && <li><button className="link" onClick={() => setDialog('teams')}>{t('side.teams')}</button></li>}
            {admin && <li><button className="link" onClick={() => setDialog('admin')}>{t('side.admin')}</button></li>}
          </ul>
        )}
      </div>
      <footer>
        <span className="grow">{snapshot.me.display_name}<br /><span className="quiet small">{short(snapshot.me.user)}</span></span>
        <button className="plain" onClick={() => setDialog('settings')}>{t('side.settings')}</button>
        {me?.org_recovery && <button className="link small full" onClick={() => setDialog('settings')}>{t('side.recoverable')}</button>}
      </footer>
      {dialog === 'message' && <NewMessage onClose={close} />}
      {dialog === 'channel' && <NewChannelDialog teams={teams} onClose={close} />}
      {dialog === 'discover' && <Discover onClose={close} />}
      {dialog === 'admin' && <Admin onClose={close} />}
      {dialog === 'teams' && <Teams teams={teams} reload={load} onClose={close} />}
      {dialog === 'search' && <SearchDialog onClose={close} />}
      {dialog === 'settings' && <Settings onClose={close} />}
    </nav>
  );
}

export const LevelText = ({ level }: { level: Level }) => <><LevelIcon level={level} /> <strong>{t(`level.${level}`)}</strong> – {t(`level.${level}_short`)}</>;

function NewChannelDialog({ teams, onClose }: { teams: TeamInfo[]; onClose: () => void }) {
  const [name, setName] = useState('');
  const [topic, setTopic] = useState('');
  const [team, setTeam] = useState('');
  const [level, setLevel] = useState<Level>('protected');
  const [vis, setVis] = useState<Visibility>('private');
  const [fed, setFed] = useState(false);
  const [fresh, setFresh] = useState(false);
  const task = useTask();
  const visibility: Visibility = level !== 'open' ? 'private' : vis === 'team' && !team ? 'private' : vis;
  const canFed = level !== 'confidential' && visibility !== 'team';
  const go = async () => {
    const id = await act(core.create_channel({ kind: 'channel', team: team || null, name, topic, visibility, level, federated: fed && canFed, members: [], newcomers: fresh && visibility === 'public' }));
    onClose();
    await open(id);
  };
  return (
    <Dialog title={t('channel.title')} onClose={onClose}>
      <Form task={task} onSubmit={go} submit={t('channel.create')}>
        <Field label={t('channel.name')} value={name} onChange={setName} required focus />
        <Field label={t('channel.topic')} value={topic} onChange={setTopic} optional />
        {teams.length > 0 && <Select label={t('channel.team')} value={team} onChange={setTeam} options={[['', t('channel.no_team')], ...teams.map((x): [string, string] => [x.id, x.name])]} />}
        <Choice label={t('channel.level')} value={level} onChange={setLevel}
          options={(['protected', 'confidential', 'open'] as const).map((l) => ({ value: l, label: <LevelText level={l} />, text: t(`level.${l}_text`) }))} />
        <p className="hint">{t('channel.level_fixed')}</p>
        {level === 'open' && (
          <Choice label={t('channel.who')} value={visibility} onChange={setVis} options={[
            { value: 'private' as Visibility, label: t('channel.private') }, ...(team ? [{ value: 'team' as Visibility, label: t('channel.team_vis') }] : []), { value: 'public' as Visibility, label: t('channel.public') }]} />
        )}
        {visibility === 'public' && <Check label={t('channel.newcomers')} hint={t('channel.newcomers_hint')} checked={fresh} onChange={setFresh} />}
        {canFed && <Check label={t('channel.federated')} hint={t('channel.federated_hint')} checked={fed} onChange={setFed} />}
      </Form>
    </Dialog>
  );
}

function Discover({ onClose }: { onClose: () => void }) {
  const { snapshot } = useRelay();
  const [q, setQ] = useState('');
  const [list, setList] = useState<ChannelInfo[]>();
  const task = useTask();
  const { run } = task;
  useEffect(() => {
    let old = false;
    const timer = setTimeout(() => void run(async () => {
      const found = await core.api('GET', `/v1/channels/discover?q=${encodeURIComponent(q)}`, undefined) as ChannelInfo[];
      if (!old) setList(found);
    }), 200);
    return () => { old = true; clearTimeout(timer); };
  }, [q, run]);
  const mine = new Set(snapshot?.channels.map((c) => c.info.id));
  const join = (c: ChannelInfo) => void run(async () => { await act(core.add_member(c.id, snapshot?.me.user ?? '', 'member')); await core.poll(0); onClose(); await open(c.id); });
  return (
    <Dialog title={t('discover.title')} onClose={onClose}>
      <Field label={t('discover.label')} value={q} onChange={setQ} focus />
      <Problem text={task.error} />
      <p role="status" className="hint">{list?.length === 0 ? t('discover.none') : ''}</p>
      <ul className="plain-list">
        {list?.map((c) => <li key={c.id} className="row"><LevelIcon level={c.level} /><span className="grow"><strong>{c.name}</strong><br /><span className="quiet">{c.topic}</span></span>{mine.has(c.id)
          ? <button onClick={() => { onClose(); void open(c.id); }}>{t('discover.open', { name: c.name })}</button>
          : <button onClick={() => join(c)}>{t('discover.join', { name: c.name })}</button>}</li>)}
      </ul>
    </Dialog>
  );
}

function Teams({ teams, reload, onClose }: { teams: TeamInfo[]; reload: () => Promise<void>; onClose: () => void }) {
  const [name, setName] = useState('');
  const [shown, setShown] = useState<string>();
  const task = useTask();
  const { snapshot } = useRelay();
  const may = snapshot?.me.role === 'admin' || !snapshot?.server.teams_by_admins;
  return (
    <Dialog title={t('teams.title')} onClose={onClose}>
      {!teams.length && <p>{t('teams.none')}</p>}
      {teams.map((x) => (
        <section key={x.id}>
          <h3><button className="link" aria-expanded={shown === x.id} onClick={() => setShown(shown === x.id ? undefined : x.id)}>{x.name}</button></h3>
          {shown === x.id && <TeamMembers team={x} admin={x.my_role === 'admin' || snapshot?.me.role === 'admin'} reload={reload} leave />}
        </section>
      ))}
      {may && <>
        <h3>{t('teams.create')}</h3>
        <Form task={task} submit={t('teams.create')} onSubmit={async () => { await core.api('POST', '/v1/teams', { name }); setName(''); await reload(); }}>
          <Field label={t('teams.name')} value={name} onChange={setName} required />
        </Form>
      </>}
    </Dialog>
  );
}

export function TeamMembers({ team, admin, reload, leave }: { team: { id: string; name: string }; admin: boolean; reload: () => Promise<void>; leave?: boolean }) {
  const { snapshot } = useRelay();
  const [q, setQ] = useState('');
  const list = usePages<Member>(`/v1/teams/${team.id}/members`, { q });
  const task = useTask();
  const ask = useAsk();
  const me = snapshot?.me.user ?? '';
  const change = (user: string, role: string | null) => task.run(async () => {
    await core.api('PUT', `/v1/teams/${team.id}/members`, { username: user.slice(1).split(':')[0], role });
    // Who left may no longer look at the members.
    await Promise.all([reload(), ...(role === null && user === me ? [] : [list.reload()])]);
  });
  return (
    <>
      {(q || list.total > 20) && <Field label={t('details.find')} value={q} onChange={setQ} />}
      <Problem text={task.error ?? list.error} />
      <ul className="plain-list" aria-label={t('teams.members', { name: team.name })}>
        {list.items.map((m) => (
          <li key={m.user} className="row">
            <span className="grow">{m.display_name} <span className="quiet">{short(m.user)}</span></span>
            {admin ? <Select hideLabel label={t('details.role', { name: m.display_name })} value={m.role} options={(['reader', 'member', 'admin'] as const).map((r) => [r, t(`role.${r}`)])} onChange={(r) => void change(m.user, r)} /> : t(`role.${m.role}`)}
            {admin && m.user !== me && <button className="plain" onClick={async () => { if (await ask(t('details.remove', { name: m.display_name }), t('common.remove'))) await change(m.user, null); }}>{t('details.remove', { name: m.display_name })}</button>}
          </li>
        ))}
      </ul>
      <More list={list} />
      {admin && <PersonPicker label={t('teams.add')} exclude={list.items.map((m) => m.user)} onPick={(u) => void change(u.user, 'member')} />}
      <GroupAccess kind="teams" id={team.id} admin={admin} onChange={list.reload} />
      {leave && <button onClick={async () => { if (await ask(t('teams.leave'), t('teams.leave'))) await change(me, null); }}>{t('teams.leave')}</button>}
    </>
  );
}
