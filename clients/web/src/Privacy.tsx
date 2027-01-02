// The area "Data protection" of the settings: who can reach a person, what others and the server
// learn, and what is stored.
import { useEffect, useState } from 'react';
import { covers, setCovers } from './device';
import { size, t } from './i18n';
import { LockSetting } from './Lock';
import { act, core, get, prefer, useRelay } from './relay';
import type { Device, Media, MyCard, Prefs, Privacy, StorageFacts } from './types';
import { Adder, Check, Field, Form, Group, IconButton, Line, Problem, Select, useChoices, useTask } from './ui';

/** Only what differs: what was never chosen keeps following the defaults of the server. */
function changed<T extends object>(now: T, before: T): Partial<T> {
  return Object.fromEntries(Object.entries(now).filter(([k, v]) => before[k as keyof T] !== v)) as Partial<T>;
}

export function PrivacyArea({ onGo }: { onGo: (area: 'card' | 'data') => void }) {
  const { snapshot } = useRelay();
  const [facts, setFacts] = useState<StorageFacts>();
  const [card, setCard] = useState<MyCard>();
  useEffect(() => { core.storage_facts().then(setFacts, () => {}); core.my_card().then(setCard, () => {}); }, []);
  const given = snapshot?.privacy ?? { write_first: 'shared', add_me: 'nobody', found_elsewhere: false, profile: 'shared', picture_elsewhere: true, typing: true, mail_names: false } satisfies Privacy;
  const p = useChoices<Privacy>(given, (v) => act(core.set_privacy(changed(v, get().snapshot?.privacy ?? given))));
  const mine: Pick<Prefs, 'strip' | 'media' | 'server_search'> = { strip: snapshot?.prefs.strip ?? true, media: snapshot?.prefs.media ?? 'contacts', server_search: snapshot?.prefs.server_search ?? true };
  const own = useChoices(mine, async (v) => {
    if (v.strip !== mine.strip) await prefer({ kind: 'strip', on: v.strip !== false });
    if (v.server_search !== mine.server_search) await prefer({ kind: 'server_search', on: v.server_search !== false });
    if (v.media !== mine.media) await prefer({ kind: 'media', when: v.media ?? 'contacts' });
  });
  const [hide, setHide] = useState(covers);
  if (!snapshot) return null;
  const { server } = snapshot;
  const elsewhere = !!facts?.connected.length;
  return (
    <>
      <Group title={t('priv.reach')} text={t('priv.reach_text')}>
        <Select label={t('priv.write')} value={p.now.write_first} options={[['everybody', t('priv.everybody')], ['shared', t('priv.shared')], ['nobody', t('priv.nobody')]]} onChange={(v) => p.change({ write_first: v as Privacy['write_first'] })} />
        <Select label={t('priv.add')} value={p.now.add_me} options={[['everybody', t('priv.everybody')], ['shared', t('priv.shared')], ['nobody', t('priv.asked')]]} onChange={(v) => p.change({ add_me: v as Privacy['add_me'] })} />
        {(elsewhere || p.now.found_elsewhere) && <Check label={t('priv.found')} hint={t('priv.found_hint')} checked={p.now.found_elsewhere} onChange={(v) => p.change({ found_elsewhere: v })} />}
        <Blocked />
      </Group>
      <Problem text={p.error} />
      <Group title={t('priv.seen')}>
        <Select label={t('priv.profile')} value={p.now.profile} options={[['everybody', t('priv.everybody')], ['shared', t('priv.profile_shared')]]} onChange={(v) => p.change({ profile: v as Privacy['profile'] })} />
        {elsewhere && <Check label={t('priv.picture')} hint={t('priv.picture_hint')} checked={p.now.picture_elsewhere} onChange={(v) => p.change({ picture_elsewhere: v })} />}
        <Check label={t('priv.typing')} checked={p.now.typing} onChange={(v) => p.change({ typing: v })} />
        {server.cards && <Line title={t('set.card')} text={t(card?.published ? 'priv.card_on' : 'priv.card_off')} action={<button onClick={() => onGo('card')}>{t('priv.card_open')}</button>} />}
      </Group>
      <Group title={t('priv.files')}>
        <Check label={t('priv.strip')} hint={t('priv.strip_hint')} checked={own.now.strip !== false} onChange={(v) => own.change({ strip: v })} />
        <div>
          <Select label={t('priv.media')} value={own.now.media ?? 'contacts'} options={(['always', 'wifi', 'contacts', 'tap'] as const).map((m) => [m, t(`priv.media_${m}`)])} onChange={(v) => own.change({ media: v as Media })} />
          <p className="hint">{t('priv.media_hint')}</p>
        </div>
      </Group>
      <Group title={t('priv.server')}>
        <Check label={t('priv.search')} hint={t('priv.search_hint')} checked={own.now.server_search !== false} onChange={(v) => own.change({ server_search: v })} />
        {server.email_notices && <Check label={t('priv.mail_names')} hint={t('priv.mail_names_hint')} checked={p.now.mail_names} onChange={(v) => p.change({ mail_names: v })} />}
        <ThisDevice />
      </Group>
      <Problem text={own.error} />
      <Group title={t('priv.local')}>
        <LockSetting />
        <Check label={t('priv.cover')} hint={t('priv.cover_hint')} checked={hide} onChange={(v) => { setCovers(v); setHide(v); }} />
      </Group>
      {facts && <Stored facts={facts} />}
      <Group title={t('priv.rights')}>
        <Line text={t('priv.rights_text')} action={<button onClick={() => onGo('data')}>{t('set.data')}</button>} />
      </Group>
    </>
  );
}

function Blocked() {
  const { snapshot } = useRelay();
  const [open, setOpen] = useState(false);
  const [who, setWho] = useState('');
  const task = useTask();
  const list = snapshot?.blocked ?? [];
  return (
    <Line title={t('priv.blocked')} text={t('priv.blocked_text')} action={<button aria-expanded={open} onClick={() => setOpen(!open)}>{t('priv.blocked_show', { n: list.length })}</button>}>
      {open && (
        <>
          {list.length ? <ul className="plain-list">{list.map((b) => <li key={b} className="row"><span className="grow mono">{b}</span><IconButton icon="close" label={t('req.of', { action: t('block.undo'), name: b })} onClick={() => { if (!task.busy) void task.run(() => act(core.block(b, false))); }} /></li>)}</ul> : <p className="quiet">{t('priv.blocked_none')}</p>}
          <Adder label={t('block.do')}>{(close) => (
            <Form look="inline" task={task} submit={t('block.do')} onSubmit={async () => {
              const text = who.trim().toLowerCase();
              // Names without a server belong to people from here.
              await act(core.block(text.startsWith('@') && !text.includes(':') ? `${text}:${snapshot?.server.server}` : text, true));
              setWho('');
              close();
            }}>
              <Field label={t('priv.block_who')} hint={t('priv.block_who_hint')} value={who} onChange={setWho} mono required focus />
            </Form>
          )}</Adder>
          <Problem text={task.error} />
        </>
      )}
    </Line>
  );
}

/** The server and the person see the name of this device. */
function ThisDevice() {
  const [now, setNow] = useState<Device>();
  const [name, setName] = useState('');
  const [open, setOpen] = useState(false);
  const task = useTask();
  useEffect(() => { core.devices().then((l) => setNow(l.find((d) => d.current)), () => {}); }, []);
  if (!now) return null;
  return (
    <Line title={t('priv.device')} text={t('priv.device_text', { name: now.name })} action={<button aria-expanded={open} onClick={() => { setName(now.name); setOpen(!open); }}>{t('priv.device_change')}</button>}>
      {open && (
        <Form look="inline" task={task} submit={t('common.save')} onSubmit={async () => { await core.rename_device(now.id, name.trim()); setNow({ ...now, name: name.trim() }); setOpen(false); }}>
          <Field label={t('priv.device')} value={name} onChange={setName} required focus />
        </Form>
      )}
    </Line>
  );
}

function Stored({ facts: f }: { facts: StorageFacts }) {
  const { snapshot } = useRelay();
  const notice = snapshot?.server.privacy_url;
  const rows: [string, string][] = [
    ['letters', t('priv.s_letters_text')], ['cards', t('priv.s_cards_text')], ['who', t('priv.s_who_text')], ['profile', t('priv.s_profile_text')],
    ['devices', t('priv.s_devices_text', { days: f.session_days })], ['log', t('priv.s_log_text', { days: f.audit_days })], ['mail', t('priv.s_mail_text')],
    ['space', t('priv.s_space_text', { used: size(f.used_bytes), max: size(f.max_bytes) })],
    ['servers', f.connected.length ? t('priv.s_servers_text', { servers: f.connected.join(', ') }) : t('priv.s_servers_none')],
  ];
  return (
    <Group title={t('priv.stored')}>
      <dl className="stored">{rows.map(([k, text]) => <div key={k}><dt>{t(`priv.s_${k}`)}</dt><dd>{text}</dd></div>)}</dl>
      {notice && <p><a href={notice} target="_blank" rel="noopener noreferrer">{t('auth.privacy')}</a></p>}
    </Group>
  );
}
