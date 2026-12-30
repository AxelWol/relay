// Everything that opens an account: password, recovery code or key file.
import { useState } from 'react';
import { t } from './i18n';
import { core } from './relay';
import type { SecretKind } from './types';
import { Field, FileField } from './ui';

export interface Proof { kind: SecretKind; value: string | Uint8Array; user?: string }
/** A field for one kind of secret, and what was entered. */
export function useSecret(kind: SecretKind, label?: string) {
  const [text, setText] = useState('');
  const [file, setFile] = useState<File>();
  const [pass, setPass] = useState('');
  const [locked, setLocked] = useState(false);
  const clear = () => { setText(''); setFile(undefined); setPass(''); setLocked(false); };
  const read = async (): Promise<Proof> => {
    if (kind !== 'key_file') return { kind, value: text };
    if (!file) throw { code: 'key_file' };
    // A key file has a few hundred bytes. Do not read a film into memory.
    if (file.size > 100_000) throw { code: 'key_file' };
    try {
      const [user, value] = await core.read_key_file(await file.text(), pass || undefined);
      return { kind, value, user };
    } catch (e) {
      if ((e as { code?: string }).code === 'key_file_passphrase') setLocked(true);
      throw e;
    }
  };
  const field = kind === 'key_file'
    ? (
      <>
        <FileField label={t('auth.key_file')} hint={t('auth.key_file_hint')} accept=".relaykey,.json" onChange={(f) => { setFile(f); setLocked(false); setPass(''); }} />
        {locked && <Field label={t('auth.key_file_pass')} type="password" value={pass} onChange={setPass} required focus />}
      </>
    )
    : kind === 'recovery_code'
      ? <Field key="c" label={t('auth.code')} hint={t('auth.code_hint')} value={text} onChange={setText} mono required />
      : <Field key="p" label={label ?? t('auth.password')} type="password" name="password" value={text} onChange={setText} autoComplete="current-password" required />;
  return { field, read, clear };
}
