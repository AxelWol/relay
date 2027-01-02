// The app lock: a code for this device, against people who pick it up.
import { useEffect, useState } from 'react';
import { Page } from './Auth';
import { BREAKS, covers, lock, lockAfter, setLock, setLockAfter, setTries, tries } from './device';
import { t } from './i18n';
import { core, signedOut } from './relay';
import { Field, Form, Line, Problem, Select, useAsk, useTask } from './ui';

/** Whether the code is needed now: after the start, and after a break. */
export function useLock(): [boolean, () => void] {
  const [locked, setLocked] = useState(() => !!lock());
  useEffect(() => {
    let last = Date.now();
    const look = () => { if (lock() && Date.now() - last > lockAfter() * 60_000) setLocked(true); };
    const used = () => { look(); last = Date.now(); };
    // Who only looks at the page does not use it. Coming back is not use either: first check.
    const timer = setInterval(look, 10_000);
    document.addEventListener('visibilitychange', look);
    for (const e of ['pointerdown', 'keydown']) addEventListener(e, used, true);
    return () => { clearInterval(timer); document.removeEventListener('visibilitychange', look); for (const e of ['pointerdown', 'keydown']) removeEventListener(e, used, true); };
  }, []);
  return [locked, () => setLocked(false)];
}
/** Hides everything while the person works in another window. */
export function useCover() {
  useEffect(() => {
    const look = () => document.documentElement.toggleAttribute('data-cover', covers() && (document.visibilityState === 'hidden' || !document.hasFocus()));
    addEventListener('blur', look);
    addEventListener('focus', look);
    document.addEventListener('visibilitychange', look);
    return () => { removeEventListener('blur', look); removeEventListener('focus', look); document.removeEventListener('visibilitychange', look); };
  }, []);
}

/** Checks a code and counts the wrong ones. */
async function enter(code: string) {
  const { wrong, until } = tries();
  const wait = Math.ceil((until - Date.now()) / 1000);
  if (wait > 0) return t('lock.wait', { n: wait });
  if (await core.check_lock(lock() ?? '', code)) { setTries(0, 0); return undefined; }
  const pause = await core.lock_pause(wrong + 1);
  setTries(wrong + 1, pause ? Date.now() + pause * 1000 : 0);
  return pause ? t('lock.wait', { n: pause }) : t('lock.wrong');
}

export function LockScreen({ onOpen }: { onOpen: () => void }) {
  const [code, setCode] = useState('');
  const task = useTask();
  const [problem, setProblem] = useState<string>();
  const ask = useAsk();
  const leave = async () => { if (await ask(t('set.sign_out_ask'), t('set.sign_out'))) await task.run(async () => { await core.logout().catch(() => {}); signedOut(); onOpen(); }); };
  return (
    <Page title={t('lock.locked')}>
      <Form task={task} submit={t('lock.open')} onSubmit={async () => { const p = await enter(code); setCode(''); setProblem(p); if (!p) onOpen(); }}>
        <Field label={t('lock.code')} reveal={t('lock.show')} type="password" value={code} onChange={setCode} required focus />
        <Problem text={problem} />
      </Form>
      <p className="hint">{t('lock.forgot')}</p>
      <button onClick={() => void leave()}>{t('set.sign_out')}</button>
    </Page>
  );
}

/** Switches the lock on and off. */
export function LockSetting() {
  const [on, setOn] = useState(() => !!lock());
  const [open, setOpen] = useState(false);
  const [code, setCode] = useState('');
  const [after, setAfter] = useState(lockAfter);
  const [problem, setProblem] = useState<string>();
  const task = useTask();
  const save = async () => {
    setProblem(undefined);
    if (on) {
      const p = await enter(code);
      setCode('');
      if (p) return setProblem(p);
      setLock(null);
    } else setLock(await core.make_lock(code));
    setCode('');
    setOn(!on);
    setOpen(false);
  };
  return (
    <>
      <Line title={t('lock.title')} text={t(on ? 'lock.on' : 'lock.off')} action={<button aria-expanded={open} onClick={() => { setOpen(!open); setCode(''); setProblem(undefined); task.setError(undefined); }}>{t(on ? 'lock.end' : 'lock.set')}</button>}>
        {open && (
          <Form look="inline" task={task} submit={t(on ? 'lock.end' : 'common.save')} onSubmit={save}>
            <Field label={t('lock.code')} reveal={t('lock.show')} hint={on ? undefined : t('lock.code_hint')} type="password" autoComplete="new-password" value={code} onChange={setCode} required focus />
            <Problem text={problem} />
          </Form>
        )}
      </Line>
      {on && <Select label={t('lock.after')} value={String(after)} options={BREAKS.map((n) => [String(n), t('lock.minutes', { n })])} onChange={(v) => { setLockAfter(Number(v)); setAfter(Number(v)); }} />}
    </>
  );
}
