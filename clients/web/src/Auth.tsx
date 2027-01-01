import { type ReactNode, useEffect, useState } from 'react';
import { errorText, type Lang, language, LANGUAGES, setLanguage, t } from './i18n';
import * as passkey from './passkey';
import { base, core, deviceName, get, open, set, signedIn } from './relay';
import type { SecretKind, ServerInfo } from './types';
import { applyBrand, logo, title } from './theme';
import { useSecret } from './Secret';
import { Check, Copy, Field, Form, Problem, useTask } from './ui';

function inviteFromLink(): string {
  // The code is behind '#', so it never reaches a server log. Take it out of the address bar.
  const m = /[#&]invite=([\w-]+)/.exec(location.hash);
  if (m) history.replaceState(null, '', location.pathname);
  return m?.[1] ?? '';
}

export function Auth() {
  const [invite] = useState(inviteFromLink);
  const [mode, setMode] = useState<'in' | 'new'>(invite ? 'new' : 'in');
  const [server, setServer] = useState<ServerInfo>();
  const [problem, setProblem] = useState<string>();
  const [, redraw] = useState(0);
  useEffect(() => { core.server_info(base()).then((s) => { applyBrand(s); setServer(s); }, (e) => setProblem(errorText(e))); }, []);
  return (
    <main className="start">
      <div className="brand">
        {server?.logo ? <img className="logo" src={logo(server)} alt="" /> : <img src="/icon.svg" alt="" width="56" height="56" />}
        <p className="name">{title(server)}</p>
        <p>{t('app.tagline')}</p>
      </div>
      <div className="sheet">
        <Problem text={problem} />
        {server && (mode === 'in' ? <SignIn server={server} /> : <SignUp server={server} invite={invite} />)}
        {server && (
          <p>
            {mode === 'in' ? t('auth.no_account') : t('auth.have_account')}{' '}
            <button className="link" onClick={() => setMode(mode === 'in' ? 'new' : 'in')}>{mode === 'in' ? t('auth.register') : t('auth.sign_in')}</button>
          </p>
        )}
      </div>
      <footer>
        <select className="language" aria-label={t('set.language')} value={language()} onChange={(e) => { setLanguage(e.target.value as Lang).then(() => redraw((n) => n + 1), (x) => setProblem(errorText(x))); }}>
          {Object.entries(LANGUAGES).map(([l, name]) => <option key={l} value={l} lang={l}>{name}</option>)}
        </select>
        {server?.imprint_url && <a href={server.imprint_url} rel="noreferrer">{t('auth.imprint')}</a>}
        {server?.privacy_url && <a href={server.privacy_url} rel="noreferrer">{t('auth.privacy')}</a>}
      </footer>
    </main>
  );
}

interface PasswordStore { PasswordCredential?: new (d: { id: string; password: string; name?: string }) => Credential }
const store = (window as unknown as PasswordStore).PasswordCredential;
type Way = 'password' | 'recovery_code' | 'key_file' | 'mail';

function SignIn({ server }: { server: ServerInfo }) {
  const [way, setWay] = useState<Way>('password');
  const [help, setHelp] = useState(false);
  const [name, setName] = useState('');
  const [totp, setTotp] = useState<string>();
  const [keep, setKeep] = useState(false);
  const task = useTask();
  const secret = useSecret(way === 'mail' ? 'password' : way);
  const login = async (user: string, kind: SecretKind, value: string | Uint8Array) => {
    try {
      await core.login(base(), user, kind, value, totp, deviceName());
    } catch (e) {
      if ((e as { code?: string }).code === 'totp_required' && totp === undefined) { setTotp(''); return; }
      throw e;
    }
    // The browser keeps it in its own password store, and asks before it does. This page never writes it down.
    if (keep && kind === 'password' && store && typeof value === 'string') await navigator.credentials.store(new store({ id: user, password: value })).catch(() => {});
    await signedIn();
  };
  const submit = async () => { const p = await secret.read(); await login(p.user ?? name, p.kind, p.value); };
  const withPasskey = () => void task.run(async () => {
    const m = (await core.sign_in_methods(base(), name)).filter((x) => x.kind === 'passkey');
    if (!m.length) throw { code: 'no_such_method' };
    await login(name, 'passkey', await passkey.use(m));
  });
  const change = (w: Way) => { setWay(w); setHelp(w === 'mail'); secret.clear(); task.setError(undefined); };
  const other = (w: Way, label: string) => way !== w && <li><button className="link" onClick={() => change(w)}>{label}</button></li>;
  if (way === 'mail') return <NewStart server={server} name={name} setName={setName} onBack={() => change('password')} />;
  return (
    <>
      <h1>{t('auth.sign_in_title', { server: server.display_name })}</h1>
      <Form task={task} onSubmit={submit} submit={t('auth.sign_in')} working={t('auth.deriving')}
        extra={way === 'password' && passkey.supported() && <button type="button" aria-disabled={task.busy} onClick={() => { if (name && !task.busy) withPasskey(); }}>{t('auth.use_passkey')}</button>}>
        {/* A key file knows whose it is. */}
        {way !== 'key_file' && <Field label={t('auth.username')} name="username" value={name} onChange={setName} autoComplete="username webauthn" required focus />}
        {secret.field}
        {way === 'password' && store && <Check label={t('auth.remember_password')} hint={t('auth.remember_password_hint')} checked={keep} onChange={setKeep} />}
        {totp !== undefined && <Field label={t('auth.totp')} hint={t('auth.totp_hint')} value={totp} onChange={setTotp} inputMode="numeric" autoComplete="one-time-code" pattern="[0-9 ]{6,7}" required focus />}
      </Form>
      <p><button className="link" aria-expanded={help} onClick={() => setHelp(!help)}>{t('auth.forgot')}</button></p>
      {help && (
        <section className="ways">
          <p>{t('auth.ways_text')}</p>
          <ul>
            <li>{t('auth.way_device')}</li>
            {other('password', t('auth.use_password'))}
            {other('recovery_code', t('auth.use_code'))}
            {other('key_file', t('auth.use_key_file'))}
            {server.email_reset && other('mail', t('auth.use_mail'))}
          </ul>
          <p className="hint">{t('auth.lost_all')}</p>
        </section>
      )}
    </>
  );
}

/** Everything is lost except the e-mail address: the account goes on with new keys. */
function NewStart({ server, name, setName, onBack }: { server: ServerInfo; name: string; setName: (v: string) => void; onBack: () => void }) {
  const [sent, setSent] = useState(false);
  const [code, setCode] = useState('');
  const [password, setPassword] = useState('');
  const [totp, setTotp] = useState<string>();
  const [org, setOrg] = useState(false);
  const task = useTask();
  const go = async () => {
    try {
      const recovery = await core.reset_account(base(), name, code.trim(), totp, password, deviceName(), org);
      set({ code: recovery });
    } catch (e) {
      if ((e as { code?: string }).code === 'totp_required' && totp === undefined) { setTotp(''); return; }
      throw e;
    }
    await signedIn();
  };
  return (
    <>
      <h1>{t('auth.mail_title')}</h1>
      {!sent && (
        <Form key="ask" task={task} submit={t('auth.mail_send')} onSubmit={async () => { await core.request_password_code(base(), name); setSent(true); }}>
          <p>{t('auth.mail_text')}</p>
          <p className="warning">{t('auth.mail_warn')}</p>
          <Field label={t('auth.username')} name="username" value={name} onChange={setName} autoComplete="username" required focus />
        </Form>
      )}
      {sent && (
        <Form key="new" task={task} submit={t('auth.mail_go')} working={t('auth.deriving')} onSubmit={go}>
          <p role="status">{t('auth.mail_sent')}</p>
          <Field label={t('auth.mail_code')} value={code} onChange={setCode} autoComplete="one-time-code" mono required focus />
          <Field label={t('set.new_password')} hint={t('auth.password_hint')} type="password" name="password" value={password} onChange={setPassword} autoComplete="new-password" required minLength={12} />
          {totp !== undefined && <Field label={t('auth.totp')} hint={t('auth.totp_hint')} value={totp} onChange={setTotp} inputMode="numeric" pattern="[0-9 ]{6,7}" required focus />}
          {server.org_recovery && <Check label={t('auth.org_recovery')} hint={t('auth.org_recovery_hint', { threshold: server.org_recovery.threshold })} checked={org} onChange={setOrg} />}
        </Form>
      )}
      <p><button className="link" onClick={onBack}>{t('auth.use_password')}</button></p>
    </>
  );
}

function SignUp({ server, invite: given }: { server: ServerInfo; invite: string }) {
  const [display, setDisplay] = useState('');
  const [name, setName] = useState('');
  const [password, setPassword] = useState('');
  const [invite, setInvite] = useState(given);
  const [org, setOrg] = useState(false);
  const task = useTask();
  const go = async () => {
    const code = await core.register(base(), name, display.trim() || name, password, invite.trim() || undefined, deviceName(), org, language());
    set({ code });
    await signedIn();
    // What a new person sees first.
    const bot = get().snapshot?.channels.find((c) => c.bot);
    if (bot) await open(bot.id);
  };
  return (
    <>
      <h1>{t('auth.register_title', { server: server.display_name })}</h1>
      <Form task={task} onSubmit={go} submit={t('auth.register')} working={t('auth.deriving')}>
        {server.starts_as_newcomer && !invite && <p>{t('auth.newcomer')}</p>}
        {!server.open_registration && <Field label={t('auth.invite')} hint={t('auth.invite_hint')} value={invite} onChange={setInvite} required mono />}
        <Field label={t('auth.display_name')} name="name" value={display} onChange={setDisplay} autoComplete="name" required focus />
        <Field label={t('auth.username')} hint={t('auth.username_hint')} name="username" value={name} onChange={(v) => setName(v.toLowerCase())} autoComplete="username" required />
        <Field label={t('auth.password')} hint={t('auth.password_hint')} type="password" name="password" value={password} onChange={setPassword} autoComplete="new-password" required minLength={12} />
        {server.org_recovery && <Check label={t('auth.org_recovery')} hint={t('auth.org_recovery_hint', { threshold: server.org_recovery.threshold })} checked={org} onChange={setOrg} />}
      </Form>
    </>
  );
}

export function RecoveryCode({ code, onDone }: { code: string; onDone: () => void }) {
  const [ok, setOk] = useState(false);
  return (
    <div>
      <p>{t('recovery.text')}</p>
      <p className="code" data-testid="recovery-code">{code}</p>
      <p>{t('recovery.how')}</p>
      <div className="buttons no-print">
        <Copy text={code} />
        <button onClick={() => print()}>{t('recovery.print')}</button>
      </div>
      <div className="no-print">
        <Check label={t('recovery.check')} checked={ok} onChange={setOk} />
        <button className="primary" disabled={!ok} onClick={onDone}>{t('recovery.done')}</button>
      </div>
    </div>
  );
}
export function FirstCode() {
  const { code } = get();
  return (
    <main className="start">
      <div className="sheet">
        <h1>{t('recovery.title')}</h1>
        <RecoveryCode code={code ?? ''} onDone={() => set({ code: undefined })} />
      </div>
    </main>
  );
}

export function Page({ title, children }: { title: string; children: ReactNode }) {
  return <main className="start"><div className="sheet"><h1>{title}</h1>{children}</div></main>;
}
