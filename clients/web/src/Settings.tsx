import { useEffect, useState } from 'react';
import { encode } from 'uqr';
import { dateTime, language, type Lang, LANGUAGES, setLanguage, t } from './i18n';
import * as passkey from './passkey';
import { act, core, get, loadMe, prefer, set, signedOut, useRelay } from './relay';
import { useSecret } from './Secret';
import type { Device, EarlierKeys, MailSettings, Notify, SecretKind } from './types';
import { Copy, Dialog, Field, Form, Problem, saveText, Select, useAsk, useChoices, useTask } from './ui';
import { RecoveryCode } from './Auth';
import { AvatarSettings } from './Avatar';
import { GroupChoice } from './Lists';
import { applyTheme, theme, type Theme } from './theme';

export function Settings({ onClose }: { onClose: () => void }) {
  const { snapshot, me } = useRelay();
  const [name, setName] = useState(snapshot?.me.display_name ?? '');
  const [saved, setSaved] = useState(false);
  const [mail, setMail] = useState<MailSettings>();
  const [, redraw] = useState(0);
  const profile = useTask();
  const look = useTask();
  const out = useTask();
  const ask = useAsk();
  useEffect(() => { void loadMe(); core.api('GET', '/v1/me/mail', undefined).then((v) => setMail(v as MailSettings), () => {}); }, []);
  if (!snapshot) return null;
  return (
    <Dialog title={t('set.title')} onClose={onClose} wide>
      <section>
        <h3>{t('set.profile')}</h3>
        <p className="quiet">{snapshot.me.user}</p>
        <AvatarSettings />
        <Form task={profile} submit={t('common.save')} onSubmit={async () => { setSaved(false); await core.api('PATCH', '/v1/me', { display_name: name }); set({ snapshot: { ...snapshot, me: { ...snapshot.me, display_name: name } } }); setSaved(true); }}>
          <Field label={t('auth.display_name')} value={name} onChange={setName} required autoComplete="name" />
          <p role="status">{saved && t('common.saved')}</p>
        </Form>
      </section>
      <section>
        <h3>{t('set.look')}</h3>
        <Select label={t('set.language')} value={language()} options={Object.entries(LANGUAGES)} onChange={(l) => void look.run(async () => { await setLanguage(l as Lang); set({}); redraw((n) => n + 1); await prefer({ kind: 'language', language: l }); })} />
        <Select label={t('set.theme')} value={theme()} options={[['auto', t('set.theme_auto')], ['light', t('set.theme_light')], ['dark', t('set.theme_dark')]]} onChange={(v) => { applyTheme(v as Theme); void look.run(() => prefer({ kind: 'theme', theme: v })); redraw((n) => n + 1); }} />
        <Problem text={look.error} />
      </section>
      <Notices mail={mail} />
      <MailAddress mail={mail} setMail={setMail} />
      <Security mail={mail} />
      <Earlier />
      <Devices />
      {snapshot.server.org_recovery && (
        <section>
          <h3>{t('set.org')}</h3>
          <p>{me?.org_recovery ? t('set.org_yes', { threshold: snapshot.server.org_recovery.threshold }) : t('set.org_no')}</p>
          {me && !me.org_recovery && <OrgConsent threshold={snapshot.server.org_recovery.threshold} />}
        </section>
      )}
      <Data />
      <section>
        <p className="quiet small">{t('set.profile_info', { profile: snapshot.server.crypto_profile })}</p>
        <Problem text={out.error} />
        <button onClick={async () => { if (await ask(t('set.sign_out_ask'), t('set.sign_out'))) void out.run(async () => { await core.logout().catch(() => {}); signedOut(); }); }}>{t('set.sign_out')}</button>
      </section>
    </Dialog>
  );
}

function OrgConsent({ threshold }: { threshold: number }) {
  const task = useTask();
  return <Form task={task} submit={t('set.org_allow')} onSubmit={async () => { await core.allow_org_recovery(); await loadMe(); }}><p className="hint">{t('auth.org_recovery_hint', { threshold })}</p></Form>;
}

export const often = (): [Notify, string][] => (['off', 'direct', 'hourly', 'daily', 'weekly'] as const).map((n) => [n, t(`notify.${n}`)]);

function Notices({ mail }: { mail: MailSettings | undefined }) {
  const { snapshot } = useRelay();
  const { now: n, change, error } = useChoices(snapshot?.notify ?? { app: 'direct', mail: 'off' }, (v) => act(core.api('PUT', '/v1/me/notify', v)));
  const [allowed, setAllowed] = useState('Notification' in window ? Notification.permission : undefined);
  if (!snapshot) return null;
  return (
    <section>
      <h3>{t('set.notices')}</h3>
      <p>{t('set.notices_text')}</p>
      <Select label={t('set.notice_app')} value={n.app} options={often()} onChange={(v) => change({ app: v as Notify })} />
      {n.app !== 'off' && allowed === 'default' && <button onClick={() => void Notification.requestPermission().then(setAllowed)}>{t('set.notice_permit')}</button>}
      {n.app !== 'off' && allowed === 'denied' && <p className="hint">{t('set.notice_blocked')}</p>}
      {snapshot.server.email_notices && (
        <>
          <Select label={t('set.notice_mail')} value={n.mail} options={often()} onChange={(v) => change({ mail: v as Notify })} />
          {n.mail !== 'off' && mail && !mail.address && <p className="hint">{t('set.notice_no_mail')}</p>}
        </>
      )}
      <p className="hint">{t('set.notice_what')}</p>
      <Problem text={error} />
    </section>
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
  if (!mail || !snapshot || !(snapshot.server.email_notices || snapshot.server.email_reset || mail.address)) return null;
  const load = async () => setMail(await core.api('GET', '/v1/me/mail', undefined) as MailSettings);
  return (
    <section>
      <h3>{t('set.mail')}</h3>
      <p>{t('set.mail_text')}</p>
      {mail.address && <p>{t('set.mail_now', { address: mail.address })}</p>}
      <p role="status">{note}</p>
      {mail.waiting && (
        <Form key="confirm" task={task} submit={t('set.mail_confirm')} onSubmit={async () => { await core.api('POST', '/v1/me/mail/confirm', { code: code.trim() }); setCode(''); setNote(t('set.mail_done')); await load(); }}>
          <Field label={t('auth.mail_code')} value={code} onChange={setCode} autoComplete="one-time-code" mono required focus={open} />
        </Form>
      )}
      <div className="buttons">
        <button aria-expanded={open} onClick={() => { setOpen(!open); setNote(undefined); task.setError(undefined); }}>{t('set.mail_change')}</button>
        {mail.address && <button onClick={async () => { if (await ask(t('set.mail_remove_ask'), t('set.mail_remove'))) await task.run(async () => { await core.api('DELETE', '/v1/me/mail', undefined); setNote(undefined); await load(); }); }}>{t('set.mail_remove')}</button>}
      </div>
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
      {!open && !mail.waiting && <Problem text={task.error} />}
    </section>
  );
}

/** A new password without the old one, on a device that still has the keys. */
function Forgot({ mail, onDone }: { mail: MailSettings | undefined; onDone: (note: string) => void }) {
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
    <section>
      <h3>{t('set.earlier')}</h3>
      {list.map((k) => <EarlierEntry key={k.id} k={k} reload={load} />)}
    </section>
  );
}
function EarlierEntry({ k, reload }: { k: EarlierKeys; reload: () => Promise<void> }) {
  const names: Record<SecretKind, string> = { password: t('auth.password'), recovery_code: t('auth.code'), key_file: t('auth.key_file'), passkey: 'Passkey' };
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
      }} extra={<button type="button" onClick={async () => { if (await ask(t('set.earlier_forget_ask'), t('set.earlier_forget'))) await task.run(async () => { await core.api('DELETE', `/v1/me/retired/${k.id}`, undefined); await reload(); }); }}>{t('set.earlier_forget')}</button>}>
        <Select label={t('set.earlier_with')} value={kind} options={kinds.map((x) => [x, names[x]])} onChange={(x) => { setKind(x as SecretKind); secret.clear(); }} />
        {kind !== 'passkey' && secret.field}
      </Form>
    </div>
  );
}

function Security({ mail }: { mail: MailSettings | undefined }) {
  const { me, snapshot } = useRelay();
  const [password, setPassword] = useState('');
  const [fresh, setFresh] = useState('');
  const [note, setNote] = useState<string>();
  const [code, setCode] = useState<string>();
  const [totp, setTotp] = useState<{ secret: string; text: string; uri: string }>();
  const [digits, setDigits] = useState('');
  const [what, setWhat] = useState<'password' | 'code' | 'file' | 'passkey' | 'totp'>();
  const [lost, setLost] = useState(false);
  const [phrase, setPhrase] = useState('');
  const task = useTask();
  const choose = (w: typeof what) => { setWhat(what === w ? undefined : w); setPassword(''); setLost(false); setPhrase(''); setNote(undefined); setCode(undefined); setTotp(undefined); task.setError(undefined); };
  const current = <Field label={t('set.current')} type="password" value={password} onChange={setPassword} autoComplete="current-password" required />;
  const finish = (text: string) => { setNote(text); setWhat(undefined); setPassword(''); setFresh(''); setDigits(''); void loadMe(); };
  const toggle = (w: NonNullable<typeof what>, label: string) => <button aria-expanded={what === w} onClick={() => choose(w)}>{label}</button>;
  return (
    <section>
      <h3>{t('set.security')}</h3>
      <p role="status">{note}</p>
      <div className="stack">
        {toggle('password', t('set.change_password'))}
        {what === 'password' && lost && <Forgot mail={mail} onDone={finish} />}
        {what === 'password' && !lost && (
          <Form task={task} submit={t('set.change_password')} working={t('auth.deriving')} onSubmit={async () => { await core.change_password('password', password, fresh); finish(t('set.password_changed')); }}
            extra={<button type="button" className="link" onClick={() => setLost(true)}>{t('set.forgot')}</button>}>
            {current}
            <Field label={t('set.new_password')} hint={t('auth.password_hint')} type="password" value={fresh} onChange={setFresh} autoComplete="new-password" required minLength={12} />
          </Form>
        )}
        {toggle('code', t('set.new_code'))}
        {what === 'code' && (code
          ? <RecoveryCode code={code} onDone={() => finish('')} />
          : <Form task={task} submit={t('set.new_code')} working={t('auth.deriving')} onSubmit={async () => setCode(await core.new_recovery_code('password', password))}><p>{t('set.new_code_text')}</p>{current}</Form>)}
        {toggle('file', t('set.key_file'))}
        {what === 'file' && (
          <Form task={task} submit={t('set.key_file')} working={t('auth.deriving')} onSubmit={async () => {
            const text = await core.new_key_file('password', password, phrase || undefined);
            saveText(`relay-${snapshot?.me.user.slice(1).split(':')[0]}.relaykey`, text);
            finish(t('set.key_file_done'));
          }}>
            <p>{t('set.key_file_text')}</p>
            {current}
            <Field label={t('set.key_file_pass')} hint={t('set.key_file_pass_hint')} type="password" value={phrase} onChange={setPhrase} autoComplete="new-password" optional />
          </Form>
        )}
        {passkey.supported() && toggle('passkey', t('set.passkey_add'))}
        {what === 'passkey' && (
          <Form task={task} submit={t('set.passkey_add')} working={t('auth.deriving')} onSubmit={async () => {
            const k = await passkey.create(snapshot?.me.user ?? '', snapshot?.me.display_name ?? '');
            await core.add_passkey('password', password, k.id, k.salt, k.prf);
            finish(t('set.passkey_added'));
          }}><p>{t('set.passkey_text')}</p>{current}</Form>
        )}
        {me && toggle('totp', `${t('set.totp')}: ${me.totp ? t('set.totp_disable') : t('set.totp_enable')}`)}
        {what === 'totp' && me?.totp && <Form task={task} danger submit={t('set.totp_disable')} working={t('auth.deriving')} onSubmit={async () => { await core.disable_totp('password', password); finish(''); }}><p>{t('set.totp_on')}</p>{current}</Form>}
        {what === 'totp' && me && !me.totp && !totp && (
          <Form task={task} submit={t('common.next')} onSubmit={async () => setTotp(await core.api('GET', '/v1/me/totp', undefined) as typeof totp)}><p>{t('set.totp_text')}</p></Form>
        )}
        {what === 'totp' && totp && (
          <Form task={task} submit={t('set.totp_enable')} onSubmit={async () => { await core.api('POST', '/v1/me/totp', { secret: totp.secret, code: digits.replace(/\s/g, '') }); finish(t('set.totp_on')); }}>
            <p>{t('set.totp_scan')}</p>
            <Qr text={totp.uri} label={t('set.totp_qr')} />
            <p className="code">{totp.text}</p>
            <Copy text={totp.text} />
            <Field label={t('auth.totp')} hint={t('auth.totp_hint')} value={digits} onChange={setDigits} inputMode="numeric" autoComplete="one-time-code" required />
          </Form>
        )}
      </div>
    </section>
  );
}

function Qr({ text, label }: { text: string; label: string }) {
  const { data, size } = encode(text, { border: 2 });
  const path = data.flatMap((row, y) => row.flatMap((on, x) => (on ? [`M${x} ${y}h1v1h-1z`] : []))).join('');
  return <svg className="qr" role="img" aria-label={label} viewBox={`0 0 ${size} ${size}`} width="200" height="200"><rect width={size} height={size} fill="#fff" /><path d={path} fill="#000" /></svg>;
}

function Devices() {
  const [list, setList] = useState<Device[]>([]);
  const task = useTask();
  const { run } = task;
  const ask = useAsk();
  useEffect(() => void run(async () => setList(await core.devices())), [run]);
  return (
    <section>
      <h3>{t('set.devices')}</h3>
      <Problem text={task.error} />
      <ul className="plain-list">
        {list.map((d) => (
          <li key={d.id} className="row">
            <span className="grow">{d.name} {d.current && <span className="tag">{t('set.device_this')}</span>}<br /><span className="quiet small">{t('set.device_seen', { date: dateTime(d.last_seen) })}</span></span>
            {!d.current && <button aria-label={t('set.device_remove', { name: d.name })} onClick={async () => { if (await ask(t('set.device_ask', { name: d.name }), t('set.sign_out'))) void run(async () => { await act(core.remove_device(d.id)); setList(await core.devices()); }); }}>{t('set.sign_out')}</button>}
          </li>
        ))}
      </ul>
    </section>
  );
}

export function Invite() {
  const [group, setGroup] = useState<{ id: string; name: string }>();
  const [role, setRole] = useState('member');
  const [link, setLink] = useState<string>();
  const task = useTask();
  return (
    <section>
      <h3>{t('set.invite')}</h3>
      <Form task={task} submit={t('set.invite_create')} onSubmit={async () => { const r = await core.api('POST', '/v1/invites', { role, team: null, group: group?.id ?? null }) as { token: string }; setLink(`${location.origin}/#invite=${r.token}`); }}>
        <Select label={t('set.invite_role')} value={role} onChange={setRole} options={(['member', 'newcomer', 'guest', 'bot', 'admin'] as const).map((r) => [r, t(`role.${r}`)])} />
        {role !== 'newcomer' && <GroupChoice label={t('admin.invite_group')} value={group} onChange={setGroup} />}
      </Form>
      {link && <div role="status"><p>{t('set.invite_done')}</p><p className="code small">{link}</p><Copy text={link} /></div>}
    </section>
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
    <section>
      <h3>{t('set.data')}</h3>
      <Form task={save} submit={t('set.export')} onSubmit={download}><p>{t('set.export_text')}</p></Form>
      <button aria-expanded={sure} onClick={() => setSure(!sure)}>{t('set.erase')}</button>
      {sure && (
        <Form task={erase} danger submit={t('set.erase')} working={t('auth.deriving')} onSubmit={async () => { await core.erase_account('password', password); signedOut(); }}>
          <p>{t('set.erase_text')}</p>
          <Field label={t('set.current')} type="password" value={password} onChange={setPassword} autoComplete="current-password" required />
        </Form>
      )}
    </section>
  );
}
