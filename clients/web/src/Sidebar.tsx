import { useEffect, useState } from 'react';
import { t } from './i18n';
import { act, askBot, core, open, prefer, useRelay } from './relay';
import { logo } from './theme';
import { type ChannelInfo, type ChannelView, isChat, type Level, type Member, type TeamInfo, type Visibility } from './types';
import { Adder, Check, Choice, Dialog, Field, Form, Group as Box, Icon, IconButton, LevelIcon, LevelText, Problem, Select, useAsk, useTask } from './ui';
import { ArchiveDialog, ArrangeDialog } from './Arrange';
import { Avatar } from './Avatar';
import { NewMessage, PersonDialog, PersonPicker, short } from './People';
import { Admin } from './Admin';
import { ListMenu, type MenuAt, MenuButton } from './ListMenu';
import { GroupAccess, More, usePages } from './Lists';
import { Notes, RequestsDialog } from './Requests';
import { SearchDialog } from './Search';
import { Settings } from './Settings';

type Open = 'me' | 'requests' | 'admin' | 'archive' | 'arrange' | 'message' | 'channel' | 'discover' | 'teams' | 'search' | 'settings' | 'security';

export function useTeams() {
  const [teams, setTeams] = useState<TeamInfo[]>([]);
  const load = () => core.api('GET', '/v1/teams', undefined).then((v) => setTeams(v as TeamInfo[]), () => {});
  useEffect(() => { void load(); }, []);
  return { teams, load };
}

/** The number of unread messages. Above 99 it only gets wider; screen readers still hear all of it. */
export function Unread({ n, mentions }: { n: number; mentions: number }) {
  if (!n) return null;
  return (
    <span className={mentions ? 'badge strong' : 'badge'}>
      <span aria-hidden="true">{mentions > 0 && '@'}{n > 99 ? '99+' : n}</span>
      <span className="sr">, {t('side.unread', { n })}{mentions > 0 && `, ${t('side.mentioned')}`}</span>
    </span>
  );
}

interface WithMenu { menu: MenuAt | undefined; onMenu: (at?: MenuAt) => void }

function Entry({ c, current, twin, menu, onMenu }: { c: ChannelView; current: boolean; twin: boolean } & WithMenu) {
  const { snapshot } = useRelay();
  const others = c.info.members.filter((m) => m.user !== snapshot?.me.user);
  // One person: their picture. Several: letters of the first names.
  const one = others.length === 1 ? others[0] : undefined;
  return (
    <li className="item">
      <button className={c.unread ? 'entry news' : 'entry'} aria-current={current ? 'page' : undefined} onClick={() => void open(c.id)}>
        {c.info.kind === 'channel' ? <LevelIcon level={c.info.level} /> : <Avatar user={one?.user ?? c.id} name={c.title} avatar={one?.avatar} size="small" />}
        <span className="grow">
          {c.title}
          {twin && <span className="quiet small"> {t('side.on_server', { server: c.info.hub })}</span>}
          {c.info.kind === 'channel' && <span className="sr">, {t(`level.${c.info.level}`)}</span>}
          {c.typing.length > 0 && <span className="quiet small"> …</span>}
        </span>
        <Unread n={c.unread} mentions={c.mentions} />
      </button>
      <MenuButton c={c} at={menu} onMenu={onMenu} />
    </li>
  );
}

/** A folded group still shows the open conversation, and at its heading how much is unread in all of them. */
function Group({ name, list, current, twin, folded, onFold, ...menu }: { name: string; list: ChannelView[]; current?: string; twin: (c: ChannelView) => boolean; folded: boolean; onFold: () => void } & WithMenu) {
  const shown = folded ? list.filter((c) => c.id === current) : list;
  const sum = (f: (c: ChannelView) => number) => (folded ? list.reduce((n, c) => n + f(c), 0) : 0);
  const unread = sum((c) => c.unread);
  return (
    <section aria-label={name}>
      <h2>
        <button className={unread ? 'fold news' : 'fold'} aria-expanded={!folded} onClick={onFold}>
          <Icon name={folded ? 'closed' : 'open'} size={18} />
          <span className="grow">{name}</span>
          <Unread n={unread} mentions={sum((c) => c.mentions)} />
        </button>
      </h2>
      {shown.length > 0 && <ul>{shown.map((c) => <Entry key={c.id} c={c} current={c.id === current} twin={twin(c)} {...menu} />)}</ul>}
    </section>
  );
}

export function Sidebar() {
  const { snapshot, current, me } = useRelay();
  const [dialog, setDialog] = useState<Open>();
  const [menu, setMenu] = useState<MenuAt>();
  const { teams, load } = useTeams();
  const bot = useTask();
  const cards = useTask();
  // What was just clicked, until it is stored: the list must not wait for the server.
  const [clicked, setClicked] = useState<Record<string, boolean>>({});
  const close = () => { setDialog(undefined); void load(); };
  useEffect(() => {
    // Ctrl+K is the search shortcut people know from other chat programs.
    const key = (e: KeyboardEvent) => { if ((e.ctrlKey || e.metaKey) && e.key === 'k') { e.preventDefault(); setDialog('search'); } };
    addEventListener('keydown', key);
    return () => removeEventListener('keydown', key);
  }, []);
  if (!snapshot) return null;
  const { favourites, categories, folded } = snapshot.prefs;
  const all = snapshot.channels.filter((c) => !c.archived);
  const find = (ids: string[]) => ids.flatMap((id) => all.find((c) => c.id === id) ?? []);
  const sorted = new Set([...favourites, ...categories.flatMap((x) => x.channels)]);
  const rest = all.filter((c) => !sorted.has(c.id));
  const direct = rest.filter(isChat);
  const channels = rest.filter((c) => !isChat(c));
  // Two servers may each have a channel called "News".
  const names = new Map<string, Set<string>>();
  for (const c of all) if (c.info.kind === 'channel') names.set(c.title, (names.get(c.title) ?? new Set()).add(c.info.hub));
  const byName = (l: ChannelView[]) => l.toSorted((a, b) => a.title.localeCompare(b.title));
  const groups: [string, string, ChannelView[]][] = [
    ['newest', t('side.newest'), find(snapshot.newest)],
    ['favourites', t('side.favourites'), byName(find(favourites))],
    ...categories.map((x): [string, string, ChannelView[]] => [x.id, x.name, byName(find(x.channels))]),
    ...teams.map((x): [string, string, ChannelView[]] => [x.id, x.name, channels.filter((c) => c.info.team === x.id)]),
    ['channels', t('side.channels'), channels.filter((c) => !teams.some((x) => x.id === c.info.team))],
    ['direct', t('side.direct'), direct],
  ];
  const isFolded = (group: string) => clicked[group] ?? folded.includes(group);
  const fold = async (group: string) => {
    const on = !isFolded(group);
    setClicked((x) => ({ ...x, [group]: on }));
    // If the server refuses, this device keeps the step and sends it again later.
    try { await prefer({ kind: 'fold', group, on }); } catch { /* see above */ }
    setClicked(({ [group]: last, ...x }) => (last === undefined || last === on ? x : { ...x, [group]: last }));
  };
  const admin = snapshot.me.role === 'admin';
  const newcomer = snapshot.me.role === 'newcomer';
  const may = snapshot.me.role === 'member' || admin;
  return (
    <nav className="side" aria-label={t('side.label')}>
      <header>
        {snapshot.server.logo ? <img className="logo" src={logo(snapshot.server)} alt="" /> : <img src="/icon.svg" alt="" width="28" height="28" />}
        <span className="grow"><strong>{snapshot.server.display_name}</strong></span>
        <button className="plain" aria-keyshortcuts="Control+K" onClick={() => setDialog('search')}>{t('side.search')}</button>
      </header>
      {may && <button className="primary new" onClick={() => setDialog('message')}>{t('side.new_message')}</button>}
      <div className="lists">
        <ListMenu at={menu} teams={teams} onClose={() => setMenu(undefined)} />
        <Notes list={snapshot.notes} onSecurity={() => setDialog('security')} />
        {snapshot.requests.length > 0 && <button className="entry news requests" aria-haspopup="dialog" onClick={() => setDialog('requests')}><Icon name="add" size={22} /><span className="grow">{t('req.title')}</span><span className="badge">{snapshot.requests.length}</span></button>}
        {newcomer && <p className="hint">{t('side.newcomer')}</p>}
        {!newcomer && !snapshot.channels.length && <p>{t('side.empty')}</p>}
        {groups.filter((g) => g[2].length).map(([id, name, list]) => (
          <Group key={id} name={name} list={list} current={current} twin={(c) => (names.get(c.title)?.size ?? 0) > 1} folded={isFolded(id)} onFold={() => void fold(id)} menu={menu} onMenu={setMenu} />
        ))}
        {(
          <ul className="more">
            {snapshot.channels.length > 0 && <li><button className="link" onClick={() => setDialog('arrange')}>{t('side.arrange')}</button></li>}
            {snapshot.channels.some((c) => c.archived) && <li><button className="link" onClick={() => setDialog('archive')}>{t('side.archive')}</button></li>}
            {may && (admin || !snapshot.server.channels_by_admins) && <li><button className="link" onClick={() => setDialog('channel')}>{t('side.new_channel')}</button></li>}
            {(may || newcomer) && <li><button className="link" onClick={() => setDialog('discover')}>{t('side.discover')}</button></li>}
            {may && snapshot.server.cards && !snapshot.channels.some((c) => c.community) && <li><button className="link" onClick={() => void cards.run(async () => open(await act(core.community())))}>{t('card.community')}</button><Problem text={cards.error} /></li>}
            {may && <li><button className="link" onClick={() => setDialog('teams')}>{t('side.teams')}</button></li>}
            {snapshot.server.welcome_bot && !snapshot.channels.some((c) => c.bot) && <li><button className="link" onClick={() => void bot.run(() => askBot())}>{t('help.ask_bot')}</button><Problem text={bot.error} /></li>}
            {admin && <li><button className="link" onClick={() => setDialog('admin')}>{t('side.admin')}</button></li>}
          </ul>
        )}
      </div>
      <footer>
        <button className="face-button" aria-label={snapshot.me.display_name} title={snapshot.me.display_name} onClick={() => setDialog('me')}><Avatar user={snapshot.me.user} name={snapshot.me.display_name} avatar={snapshot.me.avatar} /></button>
        <span className="grow">{snapshot.me.display_name}<br /><span className="quiet small">{short(snapshot.me.user)}</span></span>
        <button className="plain" onClick={() => setDialog('settings')}>{t('side.settings')}</button>
        {me?.org_recovery && <button className="link small full" onClick={() => setDialog('security')}>{t('side.recoverable')}</button>}
      </footer>
      {dialog === 'me' && <PersonDialog user={snapshot.me.user} name={snapshot.me.display_name} onClose={close} />}
      {dialog === 'requests' && <RequestsDialog onClose={close} />}
      {dialog === 'message' && <NewMessage onClose={close} />}
      {dialog === 'channel' && <NewChannelDialog teams={teams} onClose={close} />}
      {dialog === 'discover' && <Discover onClose={close} />}
      {dialog === 'arrange' && <ArrangeDialog onClose={close} />}
      {dialog === 'archive' && <ArchiveDialog onClose={close} />}
      {dialog === 'admin' && <Admin onClose={close} />}
      {dialog === 'teams' && <Teams teams={teams} reload={load} onClose={close} />}
      {dialog === 'search' && <SearchDialog onClose={close} />}
      {dialog === 'settings' && <Settings onClose={close} />}
      {dialog === 'security' && <Settings at="security" onClose={close} />}
    </nav>
  );
}


function NewChannelDialog({ teams, onClose }: { teams: TeamInfo[]; onClose: () => void }) {
  const [name, setName] = useState('');
  const [topic, setTopic] = useState('');
  const [team, setTeam] = useState('');
  const [level, setLevel] = useState<Level>('protected');
  const [vis, setVis] = useState<Visibility>('private');
  const [fed, setFed] = useState(false);
  const [fresh, setFresh] = useState(false);
  const [stay, setStay] = useState(false);
  const task = useTask();
  const visibility: Visibility = level !== 'open' ? 'private' : vis === 'team' && !team ? 'private' : vis;
  const canFed = level !== 'confidential' && visibility !== 'team';
  const go = async () => {
    const id = await act(core.create_channel({ kind: 'channel', team: team || null, name, topic, visibility, level, federated: fed && canFed, members: [], newcomers: fresh && visibility === 'public', keys_stay: stay && level === 'confidential' }));
    onClose();
    await open(id);
  };
  return (
    <Dialog title={t('channel.title')} onClose={onClose}>
      <Form look="stick" task={task} onSubmit={go} submit={t('channel.create')}>
        <Field label={t('channel.name')} value={name} onChange={setName} required focus />
        <Field label={t('channel.topic')} value={topic} onChange={setTopic} optional />
        {teams.length > 0 && <Select label={t('channel.team')} value={team} onChange={setTeam} options={[['', t('channel.no_team')], ...teams.map((x): [string, string] => [x.id, x.name])]} />}
        <Box>
          <div>
            <Choice label={t('channel.level')} value={level} onChange={setLevel}
              options={(['protected', 'confidential', 'open'] as const).map((l) => ({ value: l, label: <LevelText level={l} />, text: t(`level.${l}_text`) }))} />
            <p className="hint">{t('channel.level_fixed')}</p>
          </div>
        </Box>
        {level === 'confidential' && <Box><Check label={t('channel.keys_stay')} hint={t('channel.keys_stay_hint')} checked={stay} onChange={setStay} /></Box>}
        {level !== 'confidential' && <Box>
        {level === 'open' && (
          <Choice label={t('channel.who')} value={visibility} onChange={setVis} options={[
            { value: 'private' as Visibility, label: t('channel.private') }, ...(team ? [{ value: 'team' as Visibility, label: t('channel.team_vis') }] : []), { value: 'public' as Visibility, label: t('channel.public') }]} />
        )}
        {canFed && <Check label={t('channel.federated')} hint={t('channel.federated_hint')} checked={fed} onChange={setFed} />}
        {/* Last: what appears only now must not push another box away from under the pointer. */}
        {visibility === 'public' && <Check label={t('channel.newcomers')} hint={t('channel.newcomers_hint')} checked={fresh} onChange={setFresh} />}
        </Box>}
      </Form>
    </Dialog>
  );
}

function Discover({ onClose }: { onClose: () => void }) {
  const { snapshot } = useRelay();
  const [q, setQ] = useState('');
  const [list, setList] = useState<ChannelInfo[]>();
  const [away, setAway] = useState<{ channels: ChannelInfo[]; silent: string[] }>();
  const task = useTask();
  const { run } = task;
  useEffect(() => {
    let old = false;
    const timer = setTimeout(() => void run(async () => {
      const found = await core.api('GET', `/v1/channels/discover?q=${encodeURIComponent(q)}`, undefined) as ChannelInfo[];
      if (!old) setList(found);
    }), 200);
    // Other servers may take longer; what is here appears at once.
    const later = setTimeout(() => core.api('GET', `/v1/channels/discover/elsewhere?q=${encodeURIComponent(q)}`, undefined).then((v) => { if (!old) setAway(v as typeof away); }, () => { if (!old) setAway({ channels: [], silent: [] }); }), 400);
    return () => { old = true; clearTimeout(timer); clearTimeout(later); };
  }, [q, run]);
  const found = [...list ?? [], ...(away?.channels ?? []).filter((c) => !list?.some((x) => x.id === c.id))];
  const mine = new Set(snapshot?.channels.map((c) => c.info.id));
  const join = (c: ChannelInfo) => void run(async () => { await act(core.join(c.id, c.hub)); onClose(); await open(c.id); });
  return (
    <Dialog title={t('discover.title')} onClose={onClose}>
      <Field label={t('discover.label')} value={q} onChange={setQ} focus />
      <Problem text={task.error} />
      <p role="status" className="hint">{list && away && !found.length ? t('discover.none') : ''} {task.busy ? t('common.working') : ''}</p>
      <ul className="box">
        {found.map((c) => <li key={c.id} className="row"><LevelIcon level={c.level} /><span className="grow"><strong>{c.name}</strong>{c.hub !== snapshot?.server.server && <> <span className="tag">{t('side.on_server', { server: c.hub })}</span></>}<br /><span className="quiet">{[t('discover.people', { n: c.member_count }), c.topic].filter(Boolean).join(', ')}</span></span>{mine.has(c.id)
          ? <button aria-label={t('discover.open', { name: c.name })} onClick={() => { onClose(); void open(c.id); }}>{t('discover.open_short')}</button>
          : <button className="primary" aria-label={t('discover.join', { name: c.name })} onClick={() => join(c)}>{t('discover.join_short')}</button>}</li>)}
      </ul>
      {away && away.silent.length > 0 && <p className="hint">{t('discover.silent', { servers: away.silent.join(', ') })}</p>}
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
      <ul className="box">
        {teams.map((x) => (
          <li key={x.id}>
            <button className="row" aria-expanded={shown === x.id} onClick={() => setShown(shown === x.id ? undefined : x.id)}><strong className="grow">{x.name}</strong><Icon name={shown === x.id ? 'open' : 'closed'} /></button>
            {shown === x.id && <div className="inside"><TeamMembers team={x} admin={x.my_role === 'admin' || snapshot?.me.role === 'admin'} reload={reload} leave /></div>}
          </li>
        ))}
      </ul>
      {may && (
        <div className="toolbar">
          <Adder label={t('teams.new')}>{(close) => (
            <Form look="inline" task={task} submit={t('teams.create')} onSubmit={async () => { await core.api('POST', '/v1/teams', { name }); setName(''); close(); await reload(); }}>
              <Field label={t('teams.name')} value={name} onChange={setName} required focus />
            </Form>
          )}</Adder>
        </div>
      )}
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
            {admin && m.user !== me && <IconButton icon="close" label={t('details.remove', { name: m.display_name })} onClick={async () => { if (await ask(t('details.remove', { name: m.display_name }), t('common.remove'))) await change(m.user, null); }} />}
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
