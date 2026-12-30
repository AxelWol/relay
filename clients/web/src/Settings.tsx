import { useEffect, useState } from 'react';
import { encode } from 'uqr';
import { dateTime, language, type Lang, setLanguage, t } from './i18n';
import * as passkey from './passkey';
import { act, core, get, loadMe, set, signedOut, useRelay } from './relay';
import type { Device } from './types';
import { Check, Copy, Dialog, Field, Form, Problem, Select, useAsk, useTask } from './ui';
import { RecoveryCode } from './Auth';
import { applyTheme, theme, type Theme } from './theme';

export function Settings({ onClose }: { onClose: () => void }) {
  const { snapshot, me } = useRelay();
  const [name, setName] = useState(snapshot?.me.display_name ?? '');
  const [saved, setSaved] = useState(false);
  const [look, setLook] = useState<Theme>(theme());
  const [notify, setNotify] = useState(localStorage.getItem('notify') === 'yes');
  const [, redraw] = useState(0);
  const profile = useTask();
  const out = useTask();
  const ask = useAsk();
  useEffect(() => void loadMe(), []);
  if (!snapshot) return null;
  const toggleNotify = async (on: boolean) => {
    const ok = on && await Notification.requestPermission() === 'granted';
    localStorage.setItem('notify', ok ? 'yes' : 'no');
    setNotify(ok);
  };
  return (
    <Dialog title={t('set.title')} onClose={onClose} wide>
      <section>
        <h3>{t('set.profile')}</h3>
        <p className="quiet">{snapshot.me.user}</p>
        <Form task={profile} submit={t('common.save')} onSubmit={async () => { setSaved(false); await core.api('PATCH', '/v1/me', { display_name: name }); set({ snapshot: { ...snapshot, me: { ...snapshot.me, display_name: name } } }); setSaved(true); }}>
          <Field label={t('auth.display_name')} value={name} onChange={setName} required autoComplete="name" />
          <p role="status">{saved && t('common.saved')}</p>
        </Form>
      </section>
      <section>
        <h3>{t('set.look')}</h3>
        <Select label={t('set.language')} value={language()} options={[['de', 'Deutsch'], ['en', 'English']]} onChange={(l) => { setLanguage(l as Lang); set({}); redraw((n) => n + 1); }} />
        <Select label={t('set.theme')} value={look} options={[['auto', t('set.theme_auto')], ['light', t('set.theme_light')], ['dark', t('set.theme_dark')]]} onChange={(v) => { applyTheme(v as Theme); setLook(v as Theme); }} />
        {'Notification' in window && <Check label={t('set.notify')} hint={t('set.notify_hint')} checked={notify} onChange={(v) => void toggleNotify(v)} />}
      </section>
      <Security />
      <Devices />
      {snapshot.server.org_recovery && (
        <section>
          <h3>{t('set.org')}</h3>
          <p>{me?.org_recovery ? t('set.org_yes', { threshold: snapshot.server.org_recovery.threshold }) : t('set.org_no')}</p>
          {me && !me.org_recovery && <OrgConsent threshold={snapshot.server.org_recovery.threshold} />}
        </section>
      )}
      {snapshot.me.role === 'admin' && <Invite />}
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

function Security() {
  const { me, snapshot } = useRelay();
  const [password, setPassword] = useState('');
  const [fresh, setFresh] = useState('');
  const [note, setNote] = useState<string>();
  const [code, setCode] = useState<string>();
  const [totp, setTotp] = useState<{ secret: string; text: string; uri: string }>();
  const [digits, setDigits] = useState('');
  const [what, setWhat] = useState<'password' | 'code' | 'passkey' | 'totp'>();
  const task = useTask();
  const choose = (w: typeof what) => { setWhat(what === w ? undefined : w); setPassword(''); setNote(undefined); setCode(undefined); setTotp(undefined); task.setError(undefined); };
  const current = <Field label={t('set.current')} type="password" value={password} onChange={setPassword} autoComplete="current-password" required />;
  const finish = (text: string) => { setNote(text); setWhat(undefined); setPassword(''); setFresh(''); setDigits(''); void loadMe(); };
  const toggle = (w: NonNullable<typeof what>, label: string) => <button aria-expanded={what === w} onClick={() => choose(w)}>{label}</button>;
  return (
    <section>
      <h3>{t('set.security')}</h3>
      <p role="status">{note}</p>
      <div className="stack">
        {toggle('password', t('set.change_password'))}
        {what === 'password' && (
          <Form task={task} submit={t('set.change_password')} working={t('auth.deriving')} onSubmit={async () => { await core.change_password('password', password, fresh); finish(t('set.password_changed')); }}>
            {current}
            <Field label={t('set.new_password')} hint={t('auth.password_hint')} type="password" value={fresh} onChange={setFresh} autoComplete="new-password" required minLength={12} />
          </Form>
        )}
        {toggle('code', t('set.new_code'))}
        {what === 'code' && (code
          ? <RecoveryCode code={code} onDone={() => finish('')} />
          : <Form task={task} submit={t('set.new_code')} working={t('auth.deriving')} onSubmit={async () => setCode(await core.new_recovery_code('password', password))}><p>{t('set.new_code_text')}</p>{current}</Form>)}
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

function Invite() {
  const [role, setRole] = useState('member');
  const [link, setLink] = useState<string>();
  const task = useTask();
  return (
    <section>
      <h3>{t('set.invite')}</h3>
      <Form task={task} submit={t('set.invite_create')} onSubmit={async () => { const r = await core.api('POST', '/v1/invites', { role, team: null }) as { token: string }; setLink(`${location.origin}/#invite=${r.token}`); }}>
        <Select label={t('set.invite_role')} value={role} onChange={setRole} options={(['member', 'guest', 'bot', 'admin'] as const).map((r) => [r, t(`role.${r}`)])} />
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
    const u = URL.createObjectURL(new Blob([JSON.stringify(v, null, 2)], { type: 'application/json' }));
    const a = document.createElement('a');
    a.href = u;
    a.download = `relay-${get().snapshot?.me.user.slice(1).split(':')[0]}.json`;
    a.click();
    setTimeout(() => URL.revokeObjectURL(u), 60_000);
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
