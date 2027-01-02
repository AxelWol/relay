// What administrators of the server do. Nothing here gives access to messages. All lists are
// searched and paged by the server, so they also work with many thousand accounts.
import { type ReactNode, useCallback, useEffect, useState } from 'react';
import { shrinkLogo } from './Avatar';
import { dateTime, language, size, t } from './i18n';
import { GroupChoice, GroupPicker, More, usePages } from './Lists';
import { PersonPicker, short } from './People';
import { askBot, core, useRelay } from './relay';
import { Invite } from './Settings';
import { TeamMembers } from './Sidebar';
import { logo } from './theme';
import type { Account, AuditEntry, ChannelRow, GroupInfo, Overview, Privacy, ReportRow, ServerRole, Settings, TeamRow } from './types';
import { Adder, type Area as Place, Check, Choice, Field, Form, Group, Icon, IconButton, Line, LongField, Panes, Problem, Select, useAsk, useTask } from './ui';

// People and what they share, then the server itself.
const AREAS = ['overview', 'accounts', 'groups', 'teams', 'channels', 'reports', 'settings', 'log'] as const;
type Area = (typeof AREAS)[number];

export function Admin({ onClose }: { onClose: () => void }) {
  const [area, setArea] = useState<Area>('overview');
  const [waiting, setWaiting] = useState(false);
  const go = (a: Area, newcomers = false) => { setWaiting(newcomers); setArea(a); };
  const areas = AREAS.map((id): Place<Area> => ({ id, label: t(`admin.${id}`), apart: id === 'accounts' || id === 'settings' }));
  return (
    <Panes title={t('admin.title')} areas={areas} area={area} onArea={go} onClose={onClose}>
      {area === 'overview' && <OverviewArea onGo={go} />}
      {area === 'settings' && <SettingsArea onClose={onClose} />}
      {area === 'accounts' && <Accounts waiting={waiting} />}
      {area === 'groups' && <Groups />}
      {area === 'teams' && <TeamsArea />}
      {area === 'channels' && <Channels />}
      {area === 'reports' && <Reports />}
      {area === 'log' && <Log />}
    </Panes>
  );
}

function OverviewArea({ onGo }: { onGo: (a: Area, newcomers?: boolean) => void }) {
  const [o, setO] = useState<Overview>();
  const [to, setTo] = useState('');
  const [sent, setSent] = useState(false);
  const load = useTask();
  const mail = useTask();
  const { run } = load;
  useEffect(() => void run(async () => setO(await core.api('GET', '/v1/admin/overview', undefined) as Overview)), [run]);
  const row = (name: string, value: ReactNode, go?: () => void) => <div><dt>{go ? <button className="link" onClick={go}>{name}</button> : name}</dt><dd>{value}</dd></div>;
  const facts = (title: string, rows: ReactNode) => <section className="group"><h4>{title}</h4><dl className="box facts">{rows}</dl></section>;
  return (
    <>
      <p>{t('admin.no_content')}</p>
      <Problem text={load.error} />
      {o && (
        <>
          {facts(t('admin.o_people'), <>
            {row(t('admin.o_accounts'), o.stats.users, () => onGo('accounts'))}
            {row(t('admin.o_newcomers'), o.newcomers, () => onGo('accounts', true))}
            {row(t('admin.teams'), o.stats.teams, () => onGo('teams'))}
            {row(t('admin.o_channels'), t('admin.o_channels_value', { all: o.stats.channels, encrypted: o.stats.encrypted_channels }), () => onGo('channels'))}
            {row(t('admin.reports'), o.reports, () => onGo('reports'))}
            {row(t('admin.o_files'), t('admin.o_files_value', { n: o.stats.files, size: size(o.stats.file_bytes) }))}
          </>)}
          {facts(t('admin.o_running'), <>
            {row(t('admin.o_backup'), o.last_backup ? `${dateTime(o.last_backup.at)} (${size(o.last_backup.bytes)})` : <strong>{t('admin.o_backup_none')}</strong>)}
            {row(t('admin.o_mail'), o.mail ?? t('admin.o_mail_off'))}
            {row(t('admin.o_peers'), o.stats.peers)}
            {row(t('admin.o_version'), o.version)}
          </>)}
        </>
      )}
      {o?.mail && (
        <Group title={t('admin.o_mail')}>
          <Form look="inline" task={mail} submit={t('admin.mail_test')} onSubmit={async () => { setSent(false); await core.api('POST', '/v1/admin/mail-test', { address: to.trim(), language: language() }); setSent(true); }}>
            <Field label={t('admin.mail_test_to')} type="email" value={to} onChange={setTo} autoComplete="email" required />
          </Form>
          <p role="status" className="done">{sent && t('admin.mail_test_done')}</p>
        </Group>
      )}
    </>
  );
}

function SettingsArea({ onClose }: { onClose: () => void }) {
  const [now, setNow] = useState<{ settings: Settings; effective: Settings }>();
  const [groups, setGroups] = useState<GroupInfo[]>([]);
  const [saved, setSaved] = useState(false);
  const [stored, setStored] = useState<Settings>();
  const task = useTask();
  const show = useTask();
  const { run } = task;
  useEffect(() => void run(async () => {
    const s = await core.api('GET', '/v1/admin/settings', undefined) as NonNullable<typeof now>;
    if (s.settings.default_groups.length) {
      const all: GroupInfo[] = [];
      // Names for the few chosen groups.
      for (let from = 0; from < 2000; from += 200) {
        const p = await core.api('GET', `/v1/groups?limit=200&offset=${from}`, undefined) as { items: GroupInfo[]; total: number };
        all.push(...p.items.filter((g) => s.settings.default_groups.includes(g.id)));
        if (from + 200 >= p.total) break;
      }
      setGroups(all);
    }
    setNow(s);
    setStored(s.settings);
  }), [run]);
  if (!now) return <Problem text={task.error} />;
  const { settings: s, effective: e } = now;
  const v = <K extends keyof Settings>(k: K) => s[k] ?? e[k];
  const put = (c: Partial<Settings>) => { setSaved(false); setNow({ ...now, settings: { ...s, ...c } }); };
  const text = (k: 'display_name' | 'brand_color' | 'imprint_url' | 'privacy_url') => (x: string) => put({ [k]: x || null });
  const number = (k: 'newcomer_days' | 'retention_days' | 'max_upload_mb' | 'session_days') => (x: string) => put({ [k]: x ? Number(x) : null });
  const yes = (k: 'teams_by_admins' | 'channels_by_admins' | 'email_notices' | 'email_reset' | 'welcome_bot' | 'cards') => (x: boolean) => put({ [k]: x });
  /** What is not stricter than usual is not stored at all. */
  const guard = (c: { [K in keyof Privacy]?: Privacy[K] | undefined }) => put({ privacy: Object.fromEntries(Object.entries({ ...s.privacy, ...c }).filter(([, x]) => x !== undefined)) });
  const save = async () => {
    const n = await core.api('PUT', '/v1/admin/settings', { ...s, welcome_message: s.welcome_message?.trim() || null, default_groups: groups.map((g) => g.id) }) as NonNullable<typeof now>;
    setNow(n);
    setStored(n.settings);
    setSaved(true);
  };
  return (
    <Form look="stick" task={task} submit={t('common.save')} saved={saved} onSubmit={save}>
      <Group title={t('admin.s_general')}>
        <Field label={t('admin.s_name')} value={String(s.display_name ?? e.display_name ?? '')} onChange={text('display_name')} required />
        <Field label={t('admin.s_imprint')} type="url" value={v('imprint_url') ?? ''} onChange={text('imprint_url')} optional />
        <Field label={t('admin.s_privacy')} type="url" value={v('privacy_url') ?? ''} onChange={text('privacy_url')} optional />
      </Group>
      <Group title={t('admin.s_look')}>
        <div className="with-color">
          <Field label={t('admin.s_color')} hint={t('admin.s_color_hint')} value={s.brand_color ?? ''} onChange={text('brand_color')} pattern="#[0-9a-fA-F]{6}" optional />
          <input className="color" type="color" aria-label={t('admin.s_color_pick')} value={/^#[0-9a-f]{6}$/i.test(s.brand_color ?? '') ? s.brand_color ?? '' : '#0b5c6b'} onChange={(x) => put({ brand_color: x.target.value })} />
        </div>
        <LogoField />
      </Group>
      <Group title={t('admin.s_joining')}>
        <Choice label={t('admin.s_registration')} value={v('registration') ?? 'invite'} onChange={(registration) => put({ registration })} options={[
          { value: 'invite', label: t('admin.s_invite') },
          { value: 'newcomer', label: t('admin.s_newcomer'), text: t('admin.s_newcomer_text') },
          { value: 'member', label: t('admin.s_member') },
        ]} />
        {v('registration') === 'newcomer' && <Field label={t('admin.s_newcomer_days')} hint={t('admin.s_newcomer_days_hint')} type="number" min={1} max={3650} value={String(s.newcomer_days ?? '')} onChange={number('newcomer_days')} optional />}
        <div>
          {groups.length > 0 && <ul className="plain-list chosen" aria-label={t('admin.s_groups')}>{groups.map((g) => <li key={g.id}>{g.name} <IconButton icon="close" label={t('details.remove', { name: g.name })} onClick={() => { setSaved(false); setGroups(groups.filter((x) => x !== g)); }} /></li>)}</ul>}
          <GroupPicker label={t('admin.s_groups')} exclude={groups.map((g) => g.id)} onPick={(g) => { setSaved(false); setGroups([...groups, g]); }} />
        </div>
      </Group>
      <Group title={t('admin.s_welcome')}>
        <Check label={t('admin.s_welcome_bot')} hint={t('admin.s_welcome_bot_hint')} checked={!!v('welcome_bot')} onChange={yes('welcome_bot')} />
        {v('welcome_bot') && <LongField label={t('admin.s_welcome_message')} hint={t('admin.s_welcome_message_hint')} value={s.welcome_message ?? ''} onChange={(x) => put({ welcome_message: x || null })} max={4000} optional />}
        {/* Only what is stored can be shown. */}
        {v('welcome_bot') && stored?.welcome_bot && stored.welcome_message === s.welcome_message && (
          <div className="buttons"><button type="button" onClick={() => void show.run(async () => { await askBot(true); onClose(); })}>{t('admin.s_welcome_try')}</button></div>
        )}
        <Problem text={show.error} />
      </Group>
      <Group title={t('card.community')}><Check label={t('admin.s_cards')} hint={t('admin.s_cards_hint')} checked={v('cards') !== false} onChange={yes('cards')} /></Group>
      <Group title={t('admin.s_rights')}>
        <Check label={t('admin.s_teams')} checked={!!v('teams_by_admins')} onChange={yes('teams_by_admins')} />
        <Check label={t('admin.s_channels')} hint={t('admin.s_channels_hint')} checked={!!v('channels_by_admins')} onChange={yes('channels_by_admins')} />
        <Field label={t('admin.s_retention')} hint={t('admin.s_retention_hint')} type="number" min={1} max={36500} value={String(s.retention_days ?? '')} onChange={number('retention_days')} optional />
      </Group>
      <Group title={t('admin.s_people')} text={t('admin.s_people_text')}>
        <Select label={t('admin.s_write')} value={s.privacy.write_first === 'nobody' ? 'nobody' : ''} options={[['', t('admin.s_write_shared')], ['nobody', t('priv.nobody')]]} onChange={(x) => guard({ write_first: x ? 'nobody' : undefined })} />
        <Check label={t('admin.s_picture')} checked={s.privacy.picture_elsewhere !== false} onChange={(x) => guard({ picture_elsewhere: x ? undefined : false })} />
        <Check label={t('admin.s_typing')} checked={s.privacy.typing !== false} onChange={(x) => guard({ typing: x ? undefined : false })} />
      </Group>
      <Group title={t('admin.o_mail')}>
        <Check label={t('admin.s_email_notices')} checked={!!v('email_notices')} onChange={yes('email_notices')} />
        <Check label={t('admin.s_email_reset')} checked={!!v('email_reset')} onChange={yes('email_reset')} />
      </Group>
      <Group title={t('admin.s_limits')}>
        <Field label={t('admin.s_upload')} type="number" min={1} max={10000} value={String(v('max_upload_mb') ?? '')} onChange={number('max_upload_mb')} required />
        <Field label={t('admin.s_session')} type="number" min={1} max={365} value={String(v('session_days') ?? '')} onChange={number('session_days')} required />
      </Group>
    </Form>
  );
}

/** Saved at once, like a profile picture. */
function LogoField() {
  const { snapshot } = useRelay();
  const [done, setDone] = useState(false);
  const task = useTask();
  if (!snapshot) return null;
  const save = (f?: File) => void task.run(async () => {
    setDone(false);
    const data = f && btoa([...await shrinkLogo(f)].map((b) => String.fromCodePoint(b)).join(''));
    await core.api('PUT', '/v1/admin/logo', { data: data ?? null });
    setDone(true);
  });
  return (
    <div className="field">
      <p className="hint">{t('admin.s_logo_hint')}</p>
      <div className="with-face">
        {snapshot.server.logo && <img className="logo" src={logo(snapshot.server)} alt="" />}
        <div className="buttons">
          <label className="button">{t('admin.s_logo_upload')}<input className="sr" type="file" accept="image/*" onChange={(e) => { const f = e.target.files?.[0]; e.target.value = ''; if (f) save(f); }} /></label>
          {snapshot.server.logo && <button type="button" onClick={() => save()}>{t('admin.s_logo_remove')}</button>}
        </div>
      </div>
      <p role="status">{done && t('common.saved')}</p>
      <Problem text={task.error} />
    </div>
  );
}

const ROLES = ['newcomer', 'member', 'guest', 'bot', 'admin'] as const;
type Deed = 'role' | 'join' | 'leave' | 'block' | 'unblock' | 'sign_out' | 'reset_totp';
const DEEDS: [Deed, string][] = [['role', 'a_set_role'], ['join', 'a_join'], ['leave', 'a_leave'], ['block', 'a_block'], ['unblock', 'a_unblock'], ['sign_out', 'a_sign_out'], ['reset_totp', 'a_reset_totp']];

/** `waiting`: shows at first only people who signed up on their own. */
function Accounts({ waiting }: { waiting: boolean }) {
  const { snapshot } = useRelay();
  const [q, setQ] = useState('');
  const [role, setRole] = useState(waiting ? 'newcomer' : '');
  const [state, setState] = useState('');
  const [group, setGroup] = useState<{ id: string; name: string }>();
  const [chosen, setChosen] = useState<Set<string> | 'all'>(new Set());
  const [note, setNote] = useState('');
  const list = usePages<Account>('/v1/admin/accounts', { q, role, blocked: state, group: group?.id });
  const none = () => setChosen(new Set());
  const n = chosen === 'all' ? list.total : chosen.size;
  const toggle = (user: string, on: boolean) => {
    const next = new Set(chosen === 'all' ? list.items.map((a) => a.user) : chosen);
    if (on) next.add(user); else next.delete(user);
    setChosen(next);
  };
  const whom = chosen === 'all'
    ? { all: { q, ...(role && { role }), ...(state && { blocked: state === 'true' }), ...(group && { group: group.id }) } }
    : { users: [...chosen] };
  const shownAll = list.items.length > 0 && (chosen === 'all' || list.items.every((a) => chosen.has(a.user)));
  return (
    <>
      <div className="toolbar">
        <Field label={t('admin.a_find')} value={q} onChange={(x) => { setQ(x); none(); }} />
        <Adder label={t('set.invite')}>{() => <Invite />}</Adder>
      </div>
      <div className="filters">
        <Select label={t('admin.a_role')} value={role} onChange={(x) => { setRole(x); none(); }} options={[['', t('admin.a_all_roles')], ...ROLES.map((r): [string, string] => [r, t(`role.${r}`)])]} />
        <Select label={t('admin.a_state')} value={state} onChange={(x) => { setState(x); none(); }} options={[['', t('admin.a_all')], ['false', t('admin.a_active')], ['true', t('admin.a_blocked')]]} />
        <GroupChoice label={t('admin.a_group')} value={group} onChange={(g) => { setGroup(g); none(); }} />
      </div>
      <Problem text={list.error} />
      {list.items.length > 0 && <Check label={t('admin.a_select_page')} checked={shownAll} onChange={(on) => setChosen(new Set(on ? list.items.map((a) => a.user) : []))} />}
      {shownAll && list.total > list.items.length && <Check label={t('admin.a_select_all', { total: list.total })} checked={chosen === 'all'} onChange={(on) => setChosen(on ? 'all' : new Set(list.items.map((a) => a.user)))} />}
      <ul className="box accounts">
        {list.items.map((a) => (
          <li key={a.user} className="row">
            <input type="checkbox" aria-label={t('admin.a_select', { name: `${a.display_name} ${short(a.user)}` })} checked={chosen === 'all' || chosen.has(a.user)} onChange={(e) => toggle(a.user, e.target.checked)} />
            <span className="grow">
              {a.display_name} <span className="quiet">{short(a.user)}{a.user === snapshot?.me.user && ` (${t('common.you')})`}</span><br />
              <span className="quiet small">{a.last_seen ? t('admin.a_seen', { date: dateTime(a.last_seen) }) : t('admin.a_never')}{a.groups.length > 0 && `. ${t('admin.groups')}: ${a.groups.join(', ')}`}</span>
            </span>
            {a.deactivated && <span className="tag">{t('admin.a_blocked')}</span>}
            <span className="tag">{t(`role.${a.role}`)}</span>
          </li>
        ))}
      </ul>
      <More list={list} />
      <p role="status">{note}</p>
      {n > 0 && <Bulk n={n} whom={whom} onDone={async (changed) => { setNote(t('admin.a_done', { n: changed })); none(); await list.reload(); }} />}
    </>
  );
}

function Bulk({ n, whom, onDone }: { n: number; whom: unknown; onDone: (changed: number) => Promise<void> }) {
  const [deed, setDeed] = useState<Deed>('role');
  const [role, setRole] = useState<ServerRole>('member');
  const [group, setGroup] = useState<{ id: string; name: string }>();
  const [password, setPassword] = useState('');
  const task = useTask();
  const ask = useAsk();
  const grouped = deed === 'join' || deed === 'leave';
  const admin = deed === 'role' && role === 'admin';
  const go = async () => {
    if (grouped && !group) return;
    if ((n > 1 || deed === 'block' || deed === 'reset_totp') && !await ask(t('admin.a_apply_ask', { n }), t(`admin.${DEEDS.find(([d]) => d === deed)?.[1]}`))) return;
    const action = { do: deed, ...(deed === 'role' && { role }), ...(grouped && { group: group?.id }) };
    const r = await core.api('POST', '/v1/admin/accounts', { whom, action, ...(admin && { confirm: await core.proof('password', password) }) }) as { changed: number };
    setPassword('');
    await onDone(r.changed);
  };
  return (
    <section className="bulk">
      <h4>{t('admin.a_selected', { n })}</h4>
      <Form look="inline" task={task} submit={t('admin.a_apply')} onSubmit={go}>
        <Select label={t('admin.a_action')} value={deed} onChange={(d) => setDeed(d as Deed)} options={DEEDS.map(([d, k]) => [d, t(`admin.${k}`)])} />
        {deed === 'role' && <Select label={t('admin.a_role')} value={role} onChange={(r) => setRole(r as ServerRole)} options={ROLES.map((r) => [r, t(`role.${r}`)])} />}
        {grouped && <GroupChoice label={t('admin.a_group')} value={group} onChange={setGroup} />}
        {admin && <Field label={t('set.current')} type="password" value={password} onChange={setPassword} autoComplete="current-password" required />}
      </Form>
    </section>
  );
}

/** A line that opens to show more. */
function Item({ title, about, children }: { title: string; about: ReactNode; children: ReactNode }) {
  const [open, setOpen] = useState(false);
  return (
    <li>
      <button className="row" aria-expanded={open} onClick={() => setOpen(!open)}><strong>{title}</strong> <span className="quiet grow">{about}</span><Icon name={open ? 'open' : 'closed'} /></button>
      {open && <div className="inside">{children}</div>}
    </li>
  );
}

function NameForm({ label, name: n, about: a, submit, onSubmit }: { label: string; name?: string; about?: string; submit: string; onSubmit: (v: { name: string; description: string }) => Promise<void> }) {
  const [name, setName] = useState(n ?? '');
  const [about, setAbout] = useState(a ?? '');
  const [saved, setSaved] = useState(false);
  const task = useTask();
  return (
    <Form task={task} submit={submit} saved={saved} onSubmit={async () => { setSaved(false); await onSubmit({ name, description: about }); if (n === undefined) { setName(''); setAbout(''); } setSaved(true); }}>
      <Field label={label} value={name} onChange={setName} required focus={n === undefined} />
      <Field label={t('admin.g_description')} value={about} onChange={setAbout} optional />
    </Form>
  );
}

function Groups() {
  const [q, setQ] = useState('');
  const list = usePages<GroupInfo>('/v1/groups', { q });
  return (
    <>
      <p>{t('admin.g_text')}</p>
      <div className="toolbar">
        <Field label={t('details.find')} value={q} onChange={setQ} />
        <Adder label={t('admin.g_new')}>{(close) => <NameForm label={t('admin.g_name')} submit={t('admin.g_create')} onSubmit={async (v) => { await core.api('POST', '/v1/admin/groups', v); close(); await list.reload(); }} />}</Adder>
      </div>
      <Problem text={list.error} />
      <ul className="box">
        {list.items.map((g) => <Item key={g.id} title={g.name} about={t('details.group_people', { n: g.members })}><GroupPane g={g} reload={list.reload} /></Item>)}
      </ul>
      <More list={list} />
    </>
  );
}

function GroupPane({ g, reload }: { g: GroupInfo; reload: () => Promise<void> }) {
  const [q, setQ] = useState('');
  const people = usePages<Account>('/v1/admin/accounts', { group: g.id, q });
  const task = useTask();
  const ask = useAsk();
  const change = (user: string, what: Deed) => void task.run(async () => { await core.api('POST', '/v1/admin/accounts', { whom: { users: [user] }, action: { do: what, group: g.id } }); await Promise.all([people.reload(), reload()]); });
  return (
    <>
      <PersonPicker label={t('admin.g_add')} exclude={people.items.map((a) => a.user)} onPick={(u) => change(u.user, 'join')} />
      {(q || people.total > 20) && <Field label={t('details.find')} value={q} onChange={setQ} />}
      <Problem text={task.error ?? people.error} />
      <ul className="plain-list" aria-label={t('teams.members', { name: g.name })}>
        {people.items.map((a) => (
          <li key={a.user} className="row">
            <span className="grow">{a.display_name} <span className="quiet">{short(a.user)}</span></span>
            <IconButton icon="close" label={t('details.remove', { name: a.display_name })} onClick={() => change(a.user, 'leave')} />
          </li>
        ))}
      </ul>
      <More list={people} />
      <NameForm label={t('admin.g_name')} name={g.name} about={g.description} submit={t('common.save')} onSubmit={async (v) => { await core.api('PATCH', `/v1/admin/groups/${g.id}`, v); await reload(); }} />
      <Delete label={t('admin.g_delete')} onClick={async () => { if (await ask(t('admin.g_delete_ask', { name: g.name }), t('admin.g_delete'))) await task.run(async () => { await core.api('DELETE', `/v1/admin/groups/${g.id}`, undefined); await reload(); }); }} />
    </>
  );
}

/** At the end of everything else, and never pressed by accident: it asks. */
const Delete = ({ label, onClick }: { label: string; onClick: () => Promise<void> }) => <div className="buttons"><button className="with-icon final" onClick={() => void onClick()}><Icon name="bin" />{label}</button></div>;

function TeamsArea() {
  const [q, setQ] = useState('');
  const list = usePages<TeamRow>('/v1/admin/teams', { q });
  return (
    <>
      <div className="toolbar">
        <Field label={t('details.find')} value={q} onChange={setQ} />
        <Adder label={t('teams.new')}>{(close) => <NameForm label={t('teams.name')} submit={t('teams.create')} onSubmit={async (v) => { await core.api('POST', '/v1/teams', v); close(); await list.reload(); }} />}</Adder>
      </div>
      <Problem text={list.error} />
      <ul className="box">
        {list.items.map((x) => <Item key={x.id} title={x.name} about={`${t('details.group_people', { n: x.members })}, ${t('admin.t_channels', { n: x.channels })}`}><TeamPane team={x} reload={list.reload} /></Item>)}
      </ul>
      <More list={list} />
    </>
  );
}
function TeamPane({ team, reload }: { team: TeamRow; reload: () => Promise<void> }) {
  const task = useTask();
  const ask = useAsk();
  return (
    <>
      <TeamMembers team={team} admin reload={reload} />
      <NameForm label={t('teams.name')} name={team.name} about={team.description} submit={t('common.save')} onSubmit={async (v) => { await core.api('PATCH', `/v1/admin/teams/${team.id}`, v); await reload(); }} />
      <Problem text={task.error} />
      <Delete label={t('admin.t_delete')} onClick={async () => { if (await ask(t('admin.t_delete_ask', { name: team.name }), t('admin.t_delete'))) await task.run(async () => { await core.api('DELETE', `/v1/admin/teams/${team.id}`, undefined); await reload(); }); }} />
    </>
  );
}

function Channels() {
  const [q, setQ] = useState('');
  const list = usePages<ChannelRow>('/v1/admin/channels', { q });
  return (
    <>
      <p>{t('admin.c_text')}</p>
      <Field label={t('details.find')} value={q} onChange={setQ} />
      <Problem text={list.error} />
      <ul className="box">
        {list.items.map((c) => (
          <Item key={c.id} title={c.name} about={[c.team, t(`level.${c.level}`), t('details.group_people', { n: c.members }), c.newcomers && t('channel.newcomers'), c.archived && t('admin.c_archived'), !c.admins && t('admin.c_no_admin')].filter(Boolean).join(', ')}>
            <ChannelPane c={c} reload={list.reload} />
          </Item>
        ))}
      </ul>
      <More list={list} />
    </>
  );
}
function ChannelPane({ c, reload }: { c: ChannelRow; reload: () => Promise<void> }) {
  const [sure, setSure] = useState(false);
  const [password, setPassword] = useState('');
  const task = useTask();
  const erase = useTask();
  const change = (v: unknown) => void task.run(async () => { await core.api('PATCH', `/v1/admin/channels/${c.id}`, v); await reload(); });
  return (
    <>
      <Problem text={task.error} />
      {c.visibility === 'public' && c.level === 'open' && <Check label={t('channel.newcomers')} hint={t('channel.newcomers_hint')} checked={c.newcomers} onChange={(newcomers) => change({ newcomers })} />}
      <PersonPicker label={t('admin.c_admin')} onPick={(u) => change({ admin: u.user })} />
      <div className="buttons">
        <button onClick={() => change({ archived: !c.archived })}>{c.archived ? t('details.unarchive') : t('details.archive')}</button>
        <button className="with-icon final" aria-expanded={sure} onClick={() => setSure(!sure)}><Icon name="bin" />{t('admin.c_delete')}</button>
      </div>
      {sure && (
        <Form task={erase} danger submit={t('admin.c_delete')} working={t('auth.deriving')} onSubmit={async () => { await core.api('POST', `/v1/admin/channels/${c.id}/delete`, { confirm: await core.proof('password', password) }); await reload(); }}>
          <p>{t('admin.c_delete_text', { name: c.name })}</p>
          <Field label={t('set.current')} type="password" value={password} onChange={setPassword} autoComplete="current-password" required />
        </Form>
      )}
    </>
  );
}

function Reports() {
  const [list, setList] = useState<ReportRow[]>();
  const task = useTask();
  const ask = useAsk();
  const { run } = task;
  const { snapshot } = useRelay();
  const load = useCallback(() => run(async () => setList(await core.api('GET', '/v1/admin/reports', undefined) as ReportRow[])), [run]);
  useEffect(() => void load(), [load]);
  const close = async (r: ReportRow) => {
    if (!await ask(t('admin.r_done_ask'), t('admin.r_done'))) return;
    await run(async () => core.api('DELETE', `/v1/admin/reports/${r.id}`, undefined));
    await load();
  };
  return (
    <>
      <p>{t('admin.r_text')}</p>
      <Problem text={task.error} />
      {list && !list.length && <p className="quiet">{t('admin.r_none')}</p>}
      {!!list?.length && (
        <ul className="box">
          {list.map((r) => (
            <li key={r.id}>
              <Line title={r.accused ? short(r.accused) : r.channel} text={<>{r.reason}<br />{r.reporter === `@system:${snapshot?.server.server}` ? '' : t('admin.r_by', { name: short(r.reporter) })} <time dateTime={r.created_at}>{dateTime(r.created_at)}</time></>}
                action={<button aria-label={t('req.of', { action: t('admin.r_done'), name: short(r.accused) })} onClick={() => void close(r)}>{t('admin.r_done')}</button>}>
                {(r.messages.length > 0 || r.excerpt) && (
                  <>
                    {r.messages.map((m) => <blockquote key={m.event} className="intro">{m.text}<br /><span className="quiet small">{t(m.proven ? 'admin.r_proven' : 'admin.r_open')}</span></blockquote>)}
                    {!r.messages.length && <blockquote className="intro">{r.excerpt}<br /><span className="quiet small">{t('admin.r_open')}</span></blockquote>}
                  </>
                )}
              </Line>
            </li>
          ))}
        </ul>
      )}
    </>
  );
}

function Log() {
  const [list, setList] = useState<AuditEntry[]>([]);
  const [end, setEnd] = useState(false);
  const task = useTask();
  const { run } = task;
  const load = useCallback((before?: number) => run(async () => {
    const more = await core.api('GET', `/v1/admin/audit${before ? `?before=${before}` : ''}`, undefined) as AuditEntry[];
    setList((old) => (before ? [...old, ...more] : more));
    setEnd(more.length < 50);
  }), [run]);
  useEffect(() => void load(), [load]);
  return (
    <>
      <p>{t('admin.l_text')}</p>
      <Problem text={task.error} />
      <ul className="box log">
        {list.map((e) => (
          <li key={e.id}>
            <span className="quiet small"><time dateTime={e.at}>{dateTime(e.at)}</time> {short(e.actor)}</span><br />
            {/* The names of actions are the same as in the admin tool. */}
            <code>{e.action}</code> {e.target} {!!e.detail && JSON.stringify(e.detail) !== '{}' && <span className="quiet small">{JSON.stringify(e.detail)}</span>}
          </li>
        ))}
      </ul>
      {!end && list.length > 0 && <button onClick={() => void load(list.at(-1)?.id)}>{t('admin.l_older')}</button>}
    </>
  );
}
