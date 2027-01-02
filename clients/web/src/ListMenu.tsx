// The menu "•••" at each conversation in the list.
import { type ReactNode, useEffect, useId, useLayoutEffect, useRef, useState } from 'react';
import { relay_menu_back, relay_menu_closed, relay_menu_open, relay_menu_page } from '../../../crates/relay-app/src/menu.js';
import { useArchive } from './Arrange';
import { Avatar } from './Avatar';
import { CardOf } from './Cards';
import { t } from './i18n';
import { AddPeople } from './People';
import { useBlock } from './Requests';
import { act, core, get, open, prefer, useRelay } from './relay';
import { often } from './Settings';
import { type ChannelView, isChat, type Notify, type TeamInfo } from './types';
import { Dialog, Field, Form, LevelText, Problem, type Task, useAsk, useTask } from './ui';

/** The conversation, and the button that opened its menu: one conversation can stand in the list twice. */
export interface MenuAt { channel: string; button: string }
type What = 'info' | 'add' | 'category';

export function MenuButton({ c, at, onMenu }: { c: ChannelView; at: MenuAt | undefined; onMenu: (at?: MenuAt) => void }) {
  const id = useId();
  const mine = at?.button === id;
  const label = t('menu.title', { name: c.title });
  return <button id={id} className="plain toggle" data-of={c.id} aria-haspopup="menu" aria-expanded={mine} aria-label={label} title={label} onClick={() => onMenu(mine ? undefined : { channel: c.id, button: id })}>•••</button>;
}

/** The open menu, and what it leads to. That stays when the menu closes or the entry moves away. */
export function ListMenu({ at, teams, onClose }: { at: MenuAt | undefined; teams: TeamInfo[]; onClose: () => void }) {
  const { snapshot } = useRelay();
  const [dialog, setDialog] = useState<{ what: What; channel: string }>();
  const task = useTask();
  const find = (id?: string) => snapshot?.channels.find((c) => c.id === id);
  const c = find(at?.channel);
  const d = find(dialog?.channel);
  const close = () => { setDialog(undefined); relay_menu_back(); };
  return (
    <>
      <Problem text={task.error} />
      {at && c && <Menu key={at.button} c={c} button={at.button} task={task} onClose={onClose} onDialog={(what) => { onClose(); setDialog({ what, channel: c.id }); }} />}
      {d && dialog?.what === 'info' && <Info c={d} teams={teams} onClose={close} />}
      {d && dialog?.what === 'add' && <AddPeople c={d} onClose={close} />}
      {d && dialog?.what === 'category' && <NewCategory c={d} onClose={close} />}
    </>
  );
}

function Item(p: { children: ReactNode; onClick: () => void; checked?: boolean; more?: boolean; back?: boolean }) {
  return (
    <button type="button" tabIndex={-1} role={p.checked === undefined ? 'menuitem' : 'menuitemradio'} aria-checked={p.checked} aria-haspopup={p.more ? 'menu' : undefined} data-back={p.back} onClick={p.onClick}>
      {p.back && <span aria-hidden="true">‹</span>}
      {p.checked !== undefined && <span className="tick" aria-hidden="true">{p.checked && '✓'}</span>}
      <span className="grow">{p.children}</span>
      {p.more && <span aria-hidden="true">›</span>}
    </button>
  );
}

function Menu({ c, button, task, onClose, onDialog }: { c: ChannelView; button: string; task: Task; onClose: () => void; onDialog: (what: What) => void }) {
  const { snapshot, current } = useRelay();
  const [page, setPage] = useState<'category' | 'notify'>();
  const id = useId();
  const ref = useRef<HTMLDivElement>(null);
  const close = useRef(onClose);
  useEffect(() => { close.current = onClose; });
  const ask = useAsk();
  const archive = useArchive(c, task);
  const block = useBlock();
  useLayoutEffect(() => {
    const m = ref.current;
    const cancel = () => close.current();
    m?.addEventListener('cancel', cancel);
    relay_menu_open(id, button);
    return () => { m?.removeEventListener('cancel', cancel); relay_menu_closed(); };
  }, [id, button]);
  const turned = useRef(false);
  useLayoutEffect(() => { if (turned.current) relay_menu_page(id); }, [id, page]);
  const turn = (to: typeof page) => { turned.current = true; setPage(to); };
  if (!snapshot) return null;
  const { favourites, categories } = snapshot.prefs;
  const star = favourites.includes(c.id);
  const now = categories.find((x) => x.channels.includes(c.id));
  const done = async (work: Promise<unknown>) => { await work; relay_menu_back(); };
  const run = (f: () => Promise<unknown>) => { onClose(); void done(task.run(f)); };
  const sort = (category: string | null) => run(() => prefer({ kind: 'sort', channel: c.id, category }));
  const leave = async () => {
    onClose();
    if (!await ask(t('details.leave_ask'), t('details.leave'))) return;
    await done(task.run(async () => {
      await core.remove_member(c.id, snapshot.me.user);
      if (get().current === c.id) await open(undefined);
      await act(Promise.resolve());
    }));
  };
  const others = c.info.kind === 'direct' ? c.info.members.filter((m) => m.user !== snapshot.me.user && !m.bot) : [];
  const one = others.length === 1 && !c.blocked ? others[0] : undefined;
  const back = <Item back onClick={() => turn(undefined)}>{t('common.back')}</Item>;
  return (
    <div ref={ref} id={id} className="menu" popover="manual" role="menu" aria-label={t('menu.title', { name: c.title })}>
      {page === 'category' && (
        <>
          {back}
          {categories.map((x) => <Item key={x.id} checked={x === now} onClick={() => sort(x.id)}>{x.name}</Item>)}
          <Item onClick={() => onDialog('category')}>{t('place.new')} …</Item>
          {now && <Item onClick={() => sort(null)}>{t('menu.take_out')}</Item>}
        </>
      )}
      {page === 'notify' && (
        <>
          {back}
          {([['', t('notify.default')], ...often()] as [string, string][]).map(([v, label]) => (
            <Item key={v} checked={(c.notify.app ?? '') === v} onClick={() => run(() => act(core.api('PUT', `/v1/channels/${c.id}/notify`, { ...c.notify, app: (v || null) as Notify | null })))}>{label}</Item>
          ))}
        </>
      )}
      {!page && (
        <>
          <Item onClick={() => onDialog('info')}>{t('menu.info')}</Item>
          {c.unread > 0 && c.id !== current && <Item onClick={() => run(() => act(core.mark_read(c.id)))}>{t('menu.read')}</Item>}
          <Item onClick={() => run(() => prefer({ kind: 'favourite', channel: c.id, on: !star }))}>{t(star ? 'menu.unfavourite' : 'menu.favourite')}</Item>
          <Item more onClick={() => turn('category')}>{t('place.category')}{now && <span className="quiet">: {now.name}</span>}</Item>
          <Item more onClick={() => turn('notify')}>{t('set.notices')}</Item>
          {c.can.add && !c.info.archived && <Item onClick={() => onDialog('add')}>{t('add.title')} …</Item>}
          <Item onClick={() => { onClose(); void done(archive.put()); }}>{t('archive.put')}</Item>
          {one && <Item onClick={() => { onClose(); void done(task.run(() => block(one.user, one.display_name))); }}>{t('block.do')} …</Item>}
          {!isChat(c) && <Item onClick={() => void leave()}>{t('details.leave')} …</Item>}
        </>
      )}
    </div>
  );
}

/** What matters about a conversation, without opening it. */
function Info({ c, teams, onClose }: { c: ChannelView; teams: TeamInfo[]; onClose: () => void }) {
  const { snapshot } = useRelay();
  const team = teams.find((x) => x.id === c.info.team);
  const category = snapshot?.prefs.categories.find((x) => x.channels.includes(c.id));
  const some = c.info.members.slice(0, 8);
  const rest = c.info.member_count - some.length;
  const others = c.info.kind === 'direct' ? c.info.members.filter((m) => m.user !== snapshot?.me.user) : [];
  const one = others.length === 1 ? others[0] : undefined;
  return (
    <Dialog title={c.title} onClose={onClose}>
      {c.info.topic && <p>{c.info.topic}</p>}
      <dl className="box facts">
        <div><dt>{t('channel.level')}</dt><dd><LevelText level={c.info.level} /></dd></div>
        {team && <div><dt>{t('channel.team')}</dt><dd>{team.name}</dd></div>}
        {category && <div><dt>{t('place.category')}</dt><dd>{category.name}</dd></div>}
        <div><dt>{t('details.keep')}</dt><dd>{c.info.retention_days ? t('details.days', { n: c.info.retention_days }) : t('details.forever')}</dd></div>
      </dl>
      {c.other_servers.length > 0 && <p className="hint">{t('details.servers', { servers: c.other_servers.join(', ') })}</p>}
      <h3>{t('details.people')} ({c.info.member_count})</h3>
      <ul className="plain-list">{some.map((m) => <li key={m.user} className="row"><Avatar user={m.user} name={m.display_name} avatar={m.avatar} size="small" /><span className="grow">{m.display_name}</span></li>)}</ul>
      {one && <CardOf user={one.user} name={one.display_name} />}
      {rest > 0 && <p className="quiet">+ {t('details.group_people', { n: rest })}</p>}
    </Dialog>
  );
}

function NewCategory({ c, onClose }: { c: ChannelView; onClose: () => void }) {
  const [name, setName] = useState('');
  const task = useTask();
  return (
    <Dialog title={t('place.new')} onClose={onClose}>
      <Form task={task} submit={t('place.create')} onSubmit={async () => {
        const id = crypto.randomUUID();
        await prefer({ kind: 'category', id, name: name.trim() });
        await prefer({ kind: 'sort', channel: c.id, category: id });
        onClose();
      }}>
        <Field label={t('place.new_name')} value={name} onChange={setName} required focus />
      </Form>
    </Dialog>
  );
}
