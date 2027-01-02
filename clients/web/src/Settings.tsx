import { type ReactNode, useCallback, useEffect, useRef, useState } from 'react';
import { encode } from 'uqr';
import { dateTime, language, type Lang, LANGUAGES, setLanguage, t } from './i18n';
import * as passkey from './passkey';
import { act, core, deviceName, get, loadMe, prefer, set, signedIn, signedOut, useRelay } from './relay';
import { secretNames, useConfirm } from './Confirm';
import { PrivacyArea } from './Privacy';
import { useSecret } from './Secret';
import type { Device, EarlierKeys, MailSettings, Notify, SecretKind } from './types';
import { type Area, Copy, Field, Form, Group, IconButton, Line, Panes, Problem, saveText, Select, useAsk, useChoices, useTask } from './ui';
import { RecoveryCode } from './Auth';
import { AvatarSettings } from './Avatar';
import { MyCardForm } from './Cards';
import { GroupChoice } from './Lists';
import { applyTheme, theme, type Theme } from './theme';

export type SettingsArea = 'profile' | 'card' | 'look' | 'notices' | 'privacy' | 'security' | 'devices' | 'data';

export function Settings({ at = 'profile', onClose }: { at?: SettingsArea; onClose: () => void }) {
  const { snapshot } = useRelay();
  const [area, setArea] = useState(at);
  const [mail, setMail] = useState<MailSettings>();
  useEffect(() => { void loadMe(); core.api('GET', '/v1/me/mail', undefined).then((v) => setMail(v as MailSettings), () => {}); }, []);
  if (!snapshot) return null;
  const areas: Area<SettingsArea>[] = [
    { id: 'profile', label: t('set.profile') }, ...(snapshot.server.cards ? [{ id: 'card' as const, label: t('set.card') }] : []), { id: 'look', label: t('set.look') }, { id: 'notices', label: t('set.notices') },
    { id: 'privacy', label: t('set.privacy'), apart: true }, { id: 'security', label: t('set.security') }, { id: 'devices', label: t('set.devices') }, { id: 'data', label: t('set.data') },
  ];
  return (
    <Panes title={t('set.title')} areas={areas} area={area} onArea={setArea} onClose={onClose}>
      {area === 'profile' && <Profile />}
      {area === 'card' && <MyCardForm />}
      {area === 'look' && <Look />}
      {area === 'notices' && <><Notices mail={mail} /><MailAddress mail={mail} setMail={setMail} /></>}
      {area === 'privacy' && <PrivacyArea onGo={setArea} />}
      {area === 'security' && <><Security mail={mail} onMail={() => setArea('notices')} /><Earlier /></>}
      {area === 'devices' && <Devices />}
      {area === 'data' && <Data />}
    </Panes>
  );
}

function Profile() {
  const { snapshot } = useRelay();
  const [name, setName] = useState(snapshot?.me.display_name ?? '');
  const [saved, setSaved] = useState(false);
  const task = useTask();
  if (!snapshot) return null;
  const save = async () => {
    setSaved(false);
    await core.api('PATCH', '/v1/me', { display_name: name });
    set({ snapshot: { ...snapshot, me: { ...snapshot.me, display_name: name } } });
    setSaved(true);
  };
  return (
    <>
      <Group title={t('set.seen')}>
        <AvatarSettings />
        <Form look="inline" task={task} submit={t('common.save')} saved={saved} onSubmit={save}>
          <Field label={t('auth.display_name')} value={name} onChange={setName} required autoComplete="name" />
        </Form>
        <Line title={t('set.address')} text={<><span className="mono">{snapshot.me.user}</span><br />{t('set.address_text')}</>} action={<Copy text={snapshot.me.user} />} />
      </Group>
      <Group><SignOut title={t('set.sign_out')} text={t('set.sign_out_text')} /></Group>
    </>
  );
}

/** Signs out this device. In the profile, where people look for it, and in the list of devices. */
function SignOut({ title, text }: { title: ReactNode; text: string }) {
  const out = useTask();
  const ask = useAsk();
  return <Line title={title} text={text} action={<button onClick={async () => { if (await ask(t('set.sign_out_ask'), t('set.sign_out'))) void out.run(async () => { await core.logout().catch(() => {}); signedOut(); }); }}>{t('set.sign_out')}</button>}>{out.error && <Problem text={out.error} />}</Line>;
}

function Look() {
  const [, redraw] = useState(0);
  const look = useTask();
  return (
    <Group>
      <Select label={t('set.language')} value={language()} options={Object.entries(LANGUAGES)} onChange={(l) => void look.run(async () => { await setLanguage(l as Lang); set({}); redraw((n) => n + 1); await prefer({ kind: 'language', language: l }); })} />
      <Select label={t('set.theme')} value={theme()} options={[['auto', t('set.theme_auto')], ['light', t('set.theme_light')], ['dark', t('set.theme_dark')]]} onChange={(v) => { applyTheme(v as Theme); void look.run(() => prefer({ kind: 'theme', theme: v })); redraw((n) => n + 1); }} />
      <Problem text={look.error} />
    </Group>
  );
}

/** Administrators together may open the account, if the person agrees. */
function Org() {
  const { me, snapshot } = useRelay();
  const task = useTask();
  const threshold = snapshot?.server.org_recovery?.threshold;
  const confirm = useConfirm();
  if (!threshold || !me) return null;
  const change = () => void task.run(async () => { await confirm(() => core.allow_org_recovery(!me.org_recovery)); await loadMe(); });
  return (
    <Line title={t('set.org')} text={me.org_recovery ? t('set.org_yes', { threshold }) : <>{t('set.org_no')} {t('auth.org_recovery_hint', { threshold })}</>}
      action={<button aria-disabled={task.busy} onClick={() => { if (!task.busy) change(); }}>{t(me.org_recovery ? 'set.org_end' : 'set.org_allow')}</button>}>
      {task.error && <Problem text={task.error} />}
    </Line>
  );
}

export const often = (): [Notify, string][] => (['off', 'direct', 'hourly', 'daily', 'weekly'] as const).map((n) => [n, t(`notify.${n}`)]);

function Notices({ mail }: { mail: MailSettings | undefined }) {
  const { snapshot } = useRelay();
  const { now: n, change, error } = useChoices(snapshot?.notify ?? { app: 'direct', mail: 'off' }, (v) => act(core.api('PUT', '/v1/me/notify', v)));
  const [allowed, setAllowed] = useState('Notification' in window ? Notification.permission : undefined);
  if (!snapshot) return null;
  return (
    <Group text={`${t('set.notices_text')} ${t('set.notice_what')}`}>
      <Select label={t('set.notice_app')} value={n.app} options={often()} onChange={(v) => change({ app: v as Notify })} />
      {n.app !== 'off' && allowed === 'default' && <div><button onClick={() => void Notification.requestPermission().then(setAllowed)}>{t('set.notice_permit')}</button></div>}
      {n.app !== 'off' && allowed === 'denied' && <p className="hint">{t('set.notice_blocked')}</p>}
      {snapshot.server.email_notices && (
        <>
          <Select label={t('set.notice_mail')} value={n.mail} options={often()} onChange={(v) => change({ mail: v as Notify })} />
          {n.mail !== 'off' && mail && !mail.address && <p className="hint">{t('set.notice_no_mail')}</p>}
        </>
      )}
      <Problem text={error} />
    </Group>
  );
}

function MailAddress({ mail, setMail }: { mail: MailSettings | undefined; setMail: (m: MailSettings) => void }) {
  const { snapshot } = useRelay();
  const [open, setOpen] = useState(false);
  const [address, setAddress] = useState('');
  const [password, setPassword] = useState('');
  const [code, setCode] = useState('');
  const [note, setNote] = useState<string>();
  const task = useTask();
  const ask = useAsk();
  const confirm = useConfirm();
  if (!mail || !snapshot || !(snapshot.server.email_notices || snapshot.server.email_reset || mail.address)) return null;
  const load = async () => setMail(await core.api('GET', '/v1/me/mail', undefined) as MailSettings);
  const remove = async () => {
    if (!await ask(t('set.mail_remove_ask'), t('set.mail_remove'))) return;
    await task.run(async () => { await confirm(() => core.api('DELETE', '/v1/me/mail', undefined)); setNote(undefined); await load(); });
  };
  return (
    <Group title={t('set.mail')}>
      <Line title={mail.address && t('set.mail_now', { address: mail.address })} text={t('set.mail_text')} note={note} action={<>
        <button aria-expanded={open} onClick={() => { setOpen(!open); setNote(undefined); task.setError(undefined); }}>{t('set.mail_change')}</button>
        {mail.address && <IconButton icon="bin" label={t('set.mail_remove')} onClick={() => void remove()} />}
      </>}>
        {open && (
          <Form key="set" task={task} submit={t('auth.mail_send')} working={t('auth.deriving')} onSubmit={async () => {
            await core.set_mail_address('password', password, address.trim(), language());
            setNote(t('set.mail_sent', { address: address.trim() }));
            setPassword('');
            setOpen(false);
            await load();
          }}>
            <Field label={t('set.mail')} type="email" name="email" value={address} onChange={setAddress} autoComplete="email" required focus />
            <Field label={t('set.current')} type="password" value={password} onChange={setPassword} autoComplete="current-password" required />
          </Form>
        )}
        {!open && !mail.waiting && task.error && <Problem text={task.error} />}
      </Line>
      {mail.waiting && !open && (
        <Form key="confirm" look="inline" task={task} submit={t('set.mail_confirm')} onSubmit={async () => { await core.api('POST', '/v1/me/mail/confirm', { code: code.trim() }); setCode(''); setNote(t('set.mail_done')); await load(); }}>
          <Field label={t('auth.mail_code')} value={code} onChange={setCode} autoComplete="one-time-code" mono required />
        </Form>
      )}
    </Group>
  );
}

/** A new password without the old one, on a device that still has the keys. */
function Forgot({ mail, onDone, onMail }: { mail: MailSettings | undefined; onDone: (note: string) => void; onMail: () => void }) {
  const { snapshot } = useRelay();
  const canMail = !!(snapshot?.server.email_reset && mail?.address);
  const [kind, setKind] = useState<'mail' | SecretKind>(canMail ? 'mail' : 'recovery_code');
  const [sent, setSent] = useState(false);
  const [code, setCode] = useState('');
  const [fresh, setFresh] = useState('');
  const task = useTask();
  const secret = useSecret(kind === 'mail' ? 'recovery_code' : kind);
  const next = <Field label={t('set.new_password')} hint={t('auth.password_hint')} type="password" value={fresh} onChange={setFresh} autoComplete="new-password" required minLength={12} />;
  const ways: [string, string][] = [...(canMail ? [['mail', t('auth.mail_code')] as [string, string]] : []), ['recovery_code', t('auth.code')], ['key_file', t('auth.key_file')]];
  return (
    <div>
      <p>{canMail ? t('set.forgot_text') : t('set.forgot_no_mail')}</p>
      {!canMail && snapshot?.server.email_reset && <button type="button" className="link" onClick={onMail}>{t('set.mail_change')}</button>}
      <Select label={t('set.confirm_with')} value={kind} options={ways} onChange={(k) => { setKind(k as SecretKind); secret.clear(); task.setError(undefined); }} />
      {kind === 'mail' && !sent && <Form key="send" task={task} submit={t('auth.mail_send')} onSubmit={async () => { await core.api('POST', '/v1/me/password-code', {}); setSent(true); }}>{null}</Form>}
      {(kind !== 'mail' || sent) && (
        <Form key="new" task={task} submit={t('set.change_password')} working={t('auth.deriving')} onSubmit={async () => {
          if (kind === 'mail') await core.change_password_by_mail(code.trim(), fresh);
          else { const p = await secret.read(); await core.change_password(p.kind, p.value, fresh); }
          onDone(t('set.password_changed'));
        }}>
          {kind === 'mail' ? <><p role="status">{t('set.mail_sent', { address: mail?.address ?? '' })}</p><Field label={t('auth.mail_code')} value={code} onChange={setCode} autoComplete="one-time-code" mono required focus /></> : secret.field}
          {next}
        </Form>
      )}
    </div>
  );
}

/** After a new start: what was written before it opens with a secret from that time. */
function Earlier() {
  const [list, setList] = useState<EarlierKeys[]>([]);
  const load = async () => setList(await core.earlier_keys());
  useEffect(() => { core.earlier_keys().then(setList, () => {}); }, []);
  if (!list.length) return null;
  return (
    <Group title={t('set.earlier')}>{list.map((k) => <EarlierEntry key={k.id} k={k} reload={load} />)}</Group>
  );
}
function EarlierEntry({ k, reload }: { k: EarlierKeys; reload: () => Promise<void> }) {
  const names = secretNames();
  const confirm = useConfirm();
  const kinds = [...new Set(k.methods.map((m) => m.kind))].filter((x) => x !== 'passkey' || passkey.supported());
  const [kind, setKind] = useState<SecretKind>(kinds[0] ?? 'password');
  const [done, setDone] = useState(false);
  const task = useTask();
  const ask = useAsk();
  const secret = useSecret(kind);
  return (
    <div>
      <p>{t('set.earlier_text', { date: dateTime(k.at) })}</p>
      <p role="status">{done && t('set.earlier_done')}</p>
      <Form task={task} submit={t('set.earlier_open')} working={t('auth.deriving')} onSubmit={async () => {
        const value = kind === 'passkey' ? await passkey.use(k.methods.filter((m) => m.kind === 'passkey')) : (await secret.read()).value;
        await act(core.open_earlier_keys(k, kind, value));
        secret.clear();
        setDone(true);
      }} extra={<button type="button" className="final" onClick={async () => { if (await ask(t('set.earlier_forget_ask'), t('set.earlier_forget'))) await task.run(async () => { await confirm(() => core.api('DELETE', `/v1/me/retired/${k.id}`, undefined)); await reload(); }); }}>{t('set.earlier_forget')}</button>}>
        <Select label={t('set.earlier_with')} value={kind} options={kinds.map((x) => [x, names[x]])} onChange={(x) => { setKind(x as SecretKind); secret.clear(); }} />
        {kind !== 'passkey' && secret.field}
      </Form>
    </div>
  );
}

type Way = 'password' | 'code' | 'file' | 'passkey' | 'totp';

function Security({ mail, onMail }: { mail: MailSettings | undefined; onMail: () => void }) {
  const { me, snapshot } = useRelay();
  const [password, setPassword] = useState('');
  const [fresh, setFresh] = useState('');
  const [note, setNote] = useState<{ at: Way; text: string }>();
  const [code, setCode] = useState<string>();
  const [totp, setTotp] = useState<{ secret: string; text: string; uri: string }>();
  const [digits, setDigits] = useState('');
  const [what, setWhat] = useState<Way>();
  const [lost, setLost] = useState(false);
  const [phrase, setPhrase] = useState('');
  const task = useTask();
  const confirm = useConfirm();
  const choose = (w: Way) => { setWhat(what === w ? undefined : w); setPassword(''); setLost(false); setPhrase(''); setNote(undefined); setCode(undefined); setTotp(undefined); task.setError(undefined); };
  const current = <Field label={t('set.current')} type="password" value={password} onChange={setPassword} autoComplete="current-password" required />;
  const finish = (text: string) => { setNote(what && { at: what, text }); setWhat(undefined); setPassword(''); setFresh(''); setDigits(''); void loadMe(); };
  /** What a line of its own looks like: its button opens the form below it. */
  const way = (w: Way, title: string, label: string, text: string | undefined, form: () => ReactNode, name?: string) => (
    <Line title={title} text={text} note={note?.at === w ? note.text : undefined} action={<button aria-expanded={what === w} aria-label={name} onClick={() => choose(w)}>{label}</button>}>
      {what === w && form()}
    </Line>
  );
  return (
    <>
      <Group title={t('auth.sign_in')}>
        {way('password', t('auth.password'), t('set.change_password'), undefined, () => (lost ? <Forgot mail={mail} onDone={finish} onMail={onMail} /> : (
          <Form task={task} submit={t('set.change_password')} working={t('auth.deriving')} onSubmit={async () => { await core.change_password('password', password, fresh); finish(t('set.password_changed')); }}
            extra={<button type="button" className="link" onClick={() => setLost(true)}>{t('set.forgot')}</button>}>
            {current}
            <Field label={t('set.new_password')} hint={t('auth.password_hint')} type="password" value={fresh} onChange={setFresh} autoComplete="new-password" required minLength={12} />
          </Form>
        )))}
        {me && way('totp', t('set.totp'), t(me.totp ? 'set.totp_disable' : 'set.totp_enable'), t(me.totp ? 'set.totp_on' : 'set.totp_text'), () => {
          if (me.totp) return <Form task={task} danger submit={t('set.totp_disable')} working={t('auth.deriving')} onSubmit={async () => { await core.disable_totp('password', password); finish(''); }}>{current}</Form>;
          if (!totp) return <Form task={task} submit={t('common.next')} onSubmit={async () => setTotp(await core.api('GET', '/v1/me/totp', undefined) as typeof totp)}>{null}</Form>;
          return (
            <Form task={task} submit={t('set.totp_enable')} onSubmit={async () => { await confirm(() => core.api('POST', '/v1/me/totp', { secret: totp.secret, code: digits.replace(/\s/g, '') })); finish(''); }}>
              <p>{t('set.totp_scan')}</p>
              <Qr text={totp.uri} label={t('set.totp_qr')} />
              <p className="code">{totp.text}</p>
              <Copy text={totp.text} />
              <Field label={t('auth.totp')} hint={t('auth.totp_hint')} value={digits} onChange={setDigits} inputMode="numeric" autoComplete="one-time-code" required />
            </Form>
          );
        }, `${t('set.totp')}: ${t(me.totp ? 'set.totp_disable' : 'set.totp_enable')}`)}
        {passkey.supported() && way('passkey', t('set.passkeys'), t('set.passkey_add'), t('set.passkey_text'), () => (
          <Form task={task} submit={t('set.passkey_add')} working={t('auth.deriving')} onSubmit={async () => {
            const k = await passkey.create(snapshot?.me.user ?? '', snapshot?.me.display_name ?? '');
            await core.add_passkey('password', password, k.id, k.salt, k.prf);
            finish(t('set.passkey_added'));
          }}>{current}</Form>
        ))}
      </Group>
      <Group title={t('set.lost')}>
        {way('code', t('auth.code'), t('set.new_code'), t('set.code_text'), () => (code
          ? <RecoveryCode code={code} onDone={() => finish('')} />
          : <Form task={task} submit={t('set.new_code')} working={t('auth.deriving')} onSubmit={async () => setCode(await core.new_recovery_code('password', password))}><p>{t('set.new_code_text')}</p>{current}</Form>))}
        {way('file', t('auth.key_file'), t('set.key_file'), t('set.file_text'), () => (
          <Form task={task} submit={t('set.key_file')} working={t('auth.deriving')} onSubmit={async () => {
            const text = await core.new_key_file('password', password, phrase || undefined);
            saveText(`relay-${snapshot?.me.user.slice(1).split(':')[0]}.relaykey`, text);
            finish(t('set.key_file_done'));
          }}>
            <p>{t('set.key_file_text')}</p>
            {current}
            <Field label={t('set.key_file_pass')} hint={t('set.key_file_pass_hint')} type="password" value={phrase} onChange={setPhrase} autoComplete="new-password" optional />
          </Form>
        ))}
        <Org />
      </Group>
    </>
  );
}

function Qr({ text, label }: { text: string; label: string }) {
  const { data, size } = encode(text, { border: 2 });
  const path = data.flatMap((row, y) => row.flatMap((on, x) => (on ? [`M${x} ${y}h1v1h-1z`] : []))).join('');
  return <svg className="qr" role="img" aria-label={label} viewBox={`0 0 ${size} ${size}`} width="200" height="200"><rect width={size} height={size} fill="#fff" /><path d={path} fill="#000" /></svg>;
}

const seen = (d: Device) => t('set.device_seen', { date: dateTime(d.last_seen) });

/**
 * Each line works on its own. The server signs the device out at once, but renewing the keys of many
 * channels takes a while, and nobody who has lost two devices should have to wait for that.
 */
function OtherDevice({ d, onGone }: { d: Device; onGone: () => Promise<void> }) {
  const task = useTask();
  const ask = useAsk();
  const confirm = useConfirm();
  const remove = async () => {
    if (task.busy || !await ask(t('set.device_ask', { name: d.name }), t('set.sign_out'))) return;
    if (await task.run(() => act(confirm(() => core.remove_device(d.id))))) await onGone().catch(() => {});
  };
  return (
    <Line title={d.name} text={seen(d)} note={task.busy ? t('set.device_going') : undefined}
      action={<button aria-disabled={task.busy} aria-label={t('set.device_remove', { name: d.name })} onClick={() => void remove()}>{t('set.sign_out')}</button>}>
      {task.error && <Problem text={task.error} />}
    </Line>
  );
}

function Devices() {
  const [list, setList] = useState<Device[]>([]);
  const task = useTask();
  const { run } = task;
  const box = useRef<HTMLUListElement>(null);
  const read = useCallback(async () => setList(await core.devices()), []);
  useEffect(() => void run(read), [run, read]);
  // The button that was pressed disappears with its line: go on at the heading.
  useEffect(() => { if (list.length && !document.activeElement?.closest('dialog')) box.current?.closest('.pane')?.querySelector<HTMLElement>('h3')?.focus(); }, [list]);
  return (
    <>
      <Problem text={task.error} />
      <ul className="box" ref={box}>
        {[...list].sort((a, b) => Number(b.current) - Number(a.current)).map((d) => (
          <li key={d.id}>
            {d.current
              ? <SignOut title={<>{d.name} <span className="tag">{t('set.device_this')}</span></>} text={seen(d)} />
              : <OtherDevice d={d} onGone={read} />}
          </li>
        ))}
      </ul>
      <Stolen />
    </>
  );
}

/** Whoever has a stolen device has the keys of the account. Signing the device out does not change that. */
function Stolen() {
  const { snapshot, me } = useRelay();
  const org = snapshot?.server.org_recovery;
  const [open, setOpen] = useState(false);
  const [kind, setKind] = useState<SecretKind>('recovery_code');
  const [password, setPassword] = useState('');
  const [totp, setTotp] = useState<string>();
  const task = useTask();
  const secret = useSecret(kind);
  const go = async () => {
    const proof = await secret.read();
    try {
      set({ code: await core.new_identity(proof.kind, proof.value, totp, password, deviceName(), me?.org_recovery === true) });
    } catch (e) {
      if ((e as { code?: string }).code === 'totp_required' && totp === undefined) { setTotp(''); return; }
      throw e;
    }
    await signedIn();
  };
  return (
    <Group title={t('set.stolen')}>
      <Line text={t('set.stolen_text')} action={<button className="final" aria-expanded={open} onClick={() => setOpen(!open)}>{t('set.stolen_go')}</button>}>
        {open && (
          <Form task={task} submit={t('set.stolen_go')} working={t('auth.deriving')} onSubmit={go}>
            <ul className="points">{[1, 2, 3, 4].map((n) => <li key={n}>{t(`set.stolen_${n}`)}</li>)}</ul>
            <Select label={t('set.stolen_proof')} value={kind} options={[['recovery_code', t('auth.code')], ['key_file', t('auth.key_file')]]} onChange={(x) => { setKind(x as SecretKind); secret.clear(); }} />
            {secret.field}
            <Field label={t('set.new_password')} hint={t('auth.password_hint')} type="password" name="password" value={password} onChange={setPassword} autoComplete="new-password" required minLength={12} />
            {totp !== undefined && <Field label={t('auth.totp')} hint={t('auth.totp_hint')} value={totp} onChange={setTotp} inputMode="numeric" pattern="[0-9 ]{6,7}" required focus />}
            {org && me?.org_recovery && <p className="quiet small">{t('set.org_yes', { threshold: org.threshold })}</p>}
          </Form>
        )}
      </Line>
    </Group>
  );
}

export function Invite() {
  const [group, setGroup] = useState<{ id: string; name: string }>();
  const [role, setRole] = useState('member');
  const [link, setLink] = useState<string>();
  const task = useTask();
  return (
    <>
      <Form task={task} submit={t('set.invite_create')} onSubmit={async () => { const r = await core.api('POST', '/v1/invites', { role, team: null, group: group?.id ?? null }) as { token: string }; setLink(`${location.origin}/#invite=${r.token}`); }}>
        <Select label={t('set.invite_role')} value={role} onChange={setRole} options={(['member', 'newcomer', 'guest', 'bot', 'admin'] as const).map((r) => [r, t(`role.${r}`)])} />
        {role !== 'newcomer' && <GroupChoice label={t('admin.invite_group')} value={group} onChange={setGroup} />}
      </Form>
      {link && <div role="status"><p>{t('set.invite_done')}</p><p className="code small">{link}</p><Copy text={link} /></div>}
    </>
  );
}

function Data() {
  const [sure, setSure] = useState(false);
  const [password, setPassword] = useState('');
  const save = useTask();
  const erase = useTask();
  const download = async () => {
    const v = await core.api('GET', '/v1/me/export', undefined);
    saveText(`relay-${get().snapshot?.me.user.slice(1).split(':')[0]}.json`, JSON.stringify(v, null, 2));
  };
  return (
    <>
      <Group>
        <Line text={t('set.export_text')} action={<button aria-disabled={save.busy} onClick={() => { if (!save.busy) void save.run(download); }}>{t('set.export')}</button>}>{save.error && <Problem text={save.error} />}</Line>
        <p className="quiet small">{t('set.profile_info', { profile: get().snapshot?.server.crypto_profile ?? '' })}</p>
      </Group>
      <Group>
        <Line text={t('set.erase_text')} action={<button className="final" aria-expanded={sure} onClick={() => setSure(!sure)}>{t('set.erase')}</button>}>
          {sure && (
            <Form task={erase} danger submit={t('set.erase')} working={t('auth.deriving')} onSubmit={async () => { await core.erase_account('password', password); signedOut(); }}>
              <Field label={t('set.current')} type="password" value={password} onChange={setPassword} autoComplete="current-password" required />
            </Form>
          )}
        </Line>
      </Group>
    </>
  );
}
