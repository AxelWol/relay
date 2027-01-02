// Some changes to the account need proof that it is really its owner who sits here.
import { createContext, type ReactNode, use, useCallback, useEffect, useState } from 'react';
import { t } from './i18n';
import * as passkey from './passkey';
import { base, core, get } from './relay';
import { useSecret } from './Secret';
import type { Method, SecretKind } from './types';
import { Dialog, Form, Select, useTask } from './ui';

type Confirm = <T>(f: () => Promise<T>) => Promise<T>;
const ConfirmContext = createContext<Confirm>((f) => f());
/** Runs an action. If the server wants proof first, asks for it once and runs the action again. */
export const useConfirm = () => use(ConfirmContext);
const needed = (e: unknown) => (e as { code?: string } | undefined)?.code === 'confirm_needed';

export const secretNames = (): Record<SecretKind, string> => ({ password: t('auth.password'), recovery_code: t('auth.code'), key_file: t('auth.key_file'), passkey: 'Passkey' });

export function ConfirmProvider({ children }: { children: ReactNode }) {
  const [waiting, setWaiting] = useState<{ done: (yes: boolean) => void }>();
  const confirm = useCallback<Confirm>(async (f) => {
    try { return await f(); } catch (e) {
      if (!needed(e) || !await new Promise<boolean>((done) => setWaiting({ done }))) throw e;
      return f();
    }
  }, []);
  const end = (yes: boolean) => { waiting?.done(yes); setWaiting(undefined); };
  return (
    <ConfirmContext value={confirm}>
      {children}
      {waiting && <Proof onEnd={end} />}
    </ConfirmContext>
  );
}

function Proof({ onEnd }: { onEnd: (yes: boolean) => void }) {
  const [methods, setMethods] = useState<Method[]>([]);
  const [kind, setKind] = useState<SecretKind>('password');
  const task = useTask();
  const secret = useSecret(kind);
  useEffect(() => {
    const name = get().snapshot?.me.user.slice(1).split(':')[0] ?? '';
    core.sign_in_methods(base(), name).then(setMethods, () => {});
  }, []);
  const kinds = [...new Set<SecretKind>(['password', ...methods.map((m) => m.kind)])].filter((k) => k !== 'passkey' || passkey.supported());
  const go = async () => {
    const value = kind === 'passkey' ? await passkey.use(methods.filter((m) => m.kind === 'passkey')) : (await secret.read()).value;
    await core.confirm_again(kind, value);
    onEnd(true);
  };
  return (
    <Dialog title={t('confirm.title')} onClose={() => onEnd(false)}>
      <p>{t('confirm.text')}</p>
      <Form task={task} submit={t('confirm.do')} working={t('auth.deriving')} onSubmit={go} extra={<button type="button" onClick={() => onEnd(false)}>{t('common.cancel')}</button>}>
        {kinds.length > 1 && <Select label={t('set.confirm_with')} value={kind} options={kinds.map((k) => [k, secretNames()[k]])} onChange={(k) => { setKind(k as SecretKind); secret.clear(); task.setError(undefined); }} />}
        {kind !== 'passkey' && secret.field}
      </Form>
    </Dialog>
  );
}
