import { type ReactNode, useEffect, useState } from 'react';
import { errorText, language, setLanguage, t } from './i18n';
import * as passkey from './passkey';
import { base, core, deviceName, get, set, signedIn } from './relay';
import type { SecretKind, ServerInfo } from './types';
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
  useEffect(() => { core.server_info(base()).then(setServer, (e) => setProblem(errorText(e))); }, []);
  const other = language() === 'de' ? 'en' : 'de';
  return (
    <main className="start">
      <div className="brand">
        <img src="/icon.svg" alt="" width="56" height="56" />
        <p className="name">Relay</p>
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
        <button className="link" lang={other} onClick={() => { setLanguage(other); redraw((n) => n + 1); }}>{other === 'de' ? 'Deutsch' : 'English'}</button>
        {server?.imprint_url && <a href={server.imprint_url} rel="noreferrer">{t('auth.imprint')}</a>}
        {server?.privacy_url && <a href={server.privacy_url} rel="noreferrer">{t('auth.privacy')}</a>}
      </footer>
    </main>
  );
}

function SignIn({ server }: { server: ServerInfo }) {
  const [kind, setKind] = useState<SecretKind>('password');
  const [name, setName] = useState('');
  const [value, setValue] = useState('');
  const [totp, setTotp] = useState<string>();
  const task = useTask();
  const login = async (kind: SecretKind, secret: string | Uint8Array) => {
    try {
      await core.login(base(), name, kind, secret, totp, deviceName());
    } catch (e) {
      if ((e as { code?: string }).code === 'totp_required' && totp === undefined) { setTotp(''); return; }
      throw e;
    }
    await signedIn();
  };
  const withPasskey = () => void task.run(async () => {
    const m = (await core.sign_in_methods(base(), name)).filter((x) => x.kind === 'passkey');
    if (!m.length) throw { code: 'no_such_method' };
    await login('passkey', await passkey.use(m));
  });
  const change = (k: SecretKind) => { setKind(k); setValue(''); task.setError(undefined); };
  return (
    <>
      <h1>{t('auth.sign_in_title', { server: server.display_name })}</h1>
      <Form task={task} onSubmit={() => login(kind, value)} submit={t('auth.sign_in')} working={t('auth.deriving')}
        extra={passkey.supported() && <button type="button" aria-disabled={task.busy} onClick={() => { if (name && !task.busy) withPasskey(); }}>{t('auth.use_passkey')}</button>}>
        <Field label={t('auth.username')} name="username" value={name} onChange={setName} autoComplete="username webauthn" required focus />
        {kind === 'password'
          ? <Field key="p" label={t('auth.password')} type="password" name="password" value={value} onChange={setValue} autoComplete="current-password" required />
          : <Field key="c" label={t('auth.code')} hint={t('auth.code_hint')} value={value} onChange={setValue} mono required focus />}
        {totp !== undefined && <Field label={t('auth.totp')} hint={t('auth.totp_hint')} value={totp} onChange={setTotp} inputMode="numeric" autoComplete="one-time-code" pattern="[0-9 ]{6,7}" required focus />}
      </Form>
      {kind === 'password'
        ? <p>{t('auth.forgot')} <button className="link" onClick={() => change('recovery_code')}>{t('auth.use_code')}</button></p>
        : <><p className="hint">{t('auth.lost_all')}</p><p><button className="link" onClick={() => change('password')}>{t('auth.use_password')}</button></p></>}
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
    const code = await core.register(base(), name, display.trim() || name, password, invite.trim() || undefined, deviceName(), org);
    set({ code });
    await signedIn();
  };
  return (
    <>
      <h1>{t('auth.register_title', { server: server.display_name })}</h1>
      <Form task={task} onSubmit={go} submit={t('auth.register')} working={t('auth.deriving')}>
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
