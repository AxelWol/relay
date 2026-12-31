// Small building blocks: fields, dialogs, announcements.
import { createContext, type FormEvent, type ReactNode, use, useCallback, useEffect, useId, useLayoutEffect, useRef, useState } from 'react';
import { errorText, t } from './i18n';
import type { Level } from './types';

/** Tells screen readers about something without moving the focus. */
export function announce(text: string) {
  const el = document.getElementById('live');
  if (!el) return;
  const p = document.createElement('p');
  p.textContent = text;
  el.append(p);
  setTimeout(() => p.remove(), 8000);
}

export function Field(p: {
  label: string; hint?: string; value: string; onChange: (v: string) => void; type?: string; autoComplete?: string; required?: boolean; optional?: boolean;
  /** Move the focus here when the field appears: only in dialogs and after a step the person took. */
  focus?: boolean; max?: number; min?: number; inputMode?: 'numeric' | 'url'; minLength?: number; pattern?: string; mono?: boolean; name?: string;
}) {
  const id = useId();
  const [show, setShow] = useState(false);
  const ref = useRef<HTMLInputElement>(null);
  const { focus } = p;
  useEffect(() => { if (focus) ref.current?.focus(); }, [focus]);
  const secret = p.type === 'password';
  return (
    <div className="field">
      <label htmlFor={id}>{p.label}{p.optional && <span className="quiet"> ({t('common.optional')})</span>}</label>
      {p.hint && <p className="hint" id={`${id}h`}>{p.hint}</p>}
      <input ref={ref} id={id} name={p.name} className={p.mono ? 'mono' : undefined} type={secret && show ? 'text' : p.type ?? 'text'} value={p.value} onChange={(e) => p.onChange(e.target.value)}
        aria-describedby={p.hint ? `${id}h` : undefined} autoComplete={p.autoComplete ?? 'off'} required={p.required} inputMode={p.inputMode} minLength={p.minLength} pattern={p.pattern} min={p.min} max={p.max}
        autoCapitalize="none" spellCheck={false} />
      {secret && <Check label={t('auth.show_password')} checked={show} onChange={setShow} />}
    </div>
  );
}
export function FileField(p: { label: string; hint?: string; accept?: string; onChange: (f: File | undefined) => void }) {
  const id = useId();
  return (
    <div className="field">
      <label htmlFor={id}>{p.label}</label>
      {p.hint && <p className="hint" id={`${id}h`}>{p.hint}</p>}
      <input id={id} type="file" accept={p.accept} required onChange={(e) => p.onChange(e.target.files?.[0])} aria-describedby={p.hint ? `${id}h` : undefined} />
    </div>
  );
}
export function Check(p: { label: string; hint?: string; checked: boolean; onChange: (v: boolean) => void }) {
  const id = useId();
  return (
    <div className="check">
      <input id={id} type="checkbox" checked={p.checked} onChange={(e) => p.onChange(e.target.checked)} aria-describedby={p.hint ? `${id}h` : undefined} />
      <label htmlFor={id}>{p.label}</label>
      {p.hint && <p className="hint" id={`${id}h`}>{p.hint}</p>}
    </div>
  );
}
export function Choice<T extends string>(p: { label: string; value: T; options: { value: T; label: ReactNode; text?: string }[]; onChange: (v: T) => void }) {
  const id = useId();
  return (
    <fieldset className="choice">
      <legend>{p.label}</legend>
      {p.options.map((o) => (
        <div key={o.value} className="check">
          <input id={`${id}${o.value}`} type="radio" name={id} checked={p.value === o.value} onChange={() => p.onChange(o.value)} aria-describedby={o.text ? `${id}${o.value}h` : undefined} />
          <label htmlFor={`${id}${o.value}`}>{o.label}</label>
          {o.text && <p className="hint" id={`${id}${o.value}h`}>{o.text}</p>}
        </div>
      ))}
    </fieldset>
  );
}
export function Select(p: { label: string; value: string; options: [string, string][]; onChange: (v: string) => void; hideLabel?: boolean }) {
  const id = useId();
  return (
    <div className="field">
      <label htmlFor={id} className={p.hideLabel ? 'sr' : undefined}>{p.label}</label>
      <select id={id} value={p.value} onChange={(e) => p.onChange(e.target.value)}>
        {p.options.map(([v, l]) => <option key={v} value={v}>{l}</option>)}
      </select>
    </div>
  );
}

/** Runs one action at a time and shows what went wrong. */
export function useTask() {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string>();
  const run = useCallback(async (f: () => Promise<unknown>) => {
    setBusy(true);
    setError(undefined);
    try {
      await f();
      return true;
    } catch (e) {
      setError(errorText(e));
      return false;
    } finally {
      setBusy(false);
    }
  }, []);
  return { busy, error, run, setError };
}
export type Task = ReturnType<typeof useTask>;

/**
 * Choices that are saved at once. Shows what was chosen without waiting, saves one after the other,
 * so that a quick second choice does not undo the first, and goes back if saving failed. Until
 * somebody chooses, `given` counts, also if it comes a moment later.
 */
export function useChoices<T extends object>(given: T, save: (v: T) => Promise<unknown>) {
  const [chosen, setChosen] = useState<T>();
  const queue = useRef(Promise.resolve());
  const task = useTask();
  const now = chosen ?? given;
  const change = (c: Partial<T>) => {
    const next = { ...now, ...c };
    setChosen(next);
    const before = queue.current;
    const work = async () => { await before; if (!await task.run(() => save(next))) setChosen(undefined); };
    queue.current = work();
  };
  return { now, change, error: task.error };
}

export const Problem = ({ text }: { text?: string | undefined }) => <div role="alert">{text && <p className="problem">{text}</p>}</div>;

export function Form(p: { task: Task; onSubmit: () => Promise<unknown>; children: ReactNode; submit: string; danger?: boolean; extra?: ReactNode; working?: string }) {
  const go = (e: FormEvent) => { e.preventDefault(); if (!p.task.busy) void p.task.run(p.onSubmit); };
  return (
    <form onSubmit={go}>
      {p.children}
      <Problem text={p.task.error} />
      <p role="status" className="hint">{p.task.busy ? p.working ?? t('common.working') : ''}</p>
      <div className="buttons">
        <button className={p.danger ? 'danger' : 'primary'} aria-disabled={p.task.busy}>{p.submit}</button>
        {p.extra}
      </div>
    </form>
  );
}

/** The browser's own dialog keeps the focus inside, closes with Escape and gives the focus back. */
export function Dialog(p: { title: string; onClose: () => void; children: ReactNode; wide?: boolean }) {
  const ref = useRef<HTMLDialogElement>(null);
  const id = useId();
  // Layout effects: open before fields inside ask for the focus, close while still in the page so
  // that the browser can give the focus back.
  useLayoutEffect(() => {
    const d = ref.current;
    if (d && !d.open) d.showModal();
    return () => d?.close();
  }, []);
  return (
    <dialog ref={ref} className={p.wide ? 'wide' : undefined} aria-labelledby={id} onClose={p.onClose} onCancel={(e) => { e.preventDefault(); p.onClose(); }}>
      <header>
        <h2 id={id}>{p.title}</h2>
        <button className="plain" onClick={p.onClose}>{t('common.close')}</button>
      </header>
      {p.children}
    </dialog>
  );
}

/** Gives the person a file made on this device. */
export function saveText(name: string, text: BlobPart, type = 'application/json') {
  const u = URL.createObjectURL(new Blob([text], { type }));
  const a = document.createElement('a');
  a.href = u;
  a.download = name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(u), 60_000);
}

type Ask = (question: string, action: string) => Promise<boolean>;
const AskContext = createContext<Ask>(async () => false);
export const useAsk = () => use(AskContext);
export function AskProvider({ children }: { children: ReactNode }) {
  const [q, setQ] = useState<{ question: string; action: string; done: (v: boolean) => void }>();
  const ask = useCallback<Ask>((question, action) => new Promise((done) => setQ({ question, action, done })), []);
  const end = (v: boolean) => { q?.done(v); setQ(undefined); };
  return (
    <AskContext value={ask}>
      {children}
      {q && (
        <Dialog title={q.action} onClose={() => end(false)}>
          <p>{q.question}</p>
          <div className="buttons">
            <button className="danger" onClick={() => end(true)}>{q.action}</button>
            <button onClick={() => end(false)}>{t('common.cancel')}</button>
          </div>
        </Dialog>
      )}
    </AskContext>
  );
}

export function Copy({ text }: { text: string }) {
  const [done, setDone] = useState(false);
  const copy = async () => { await navigator.clipboard.writeText(text); setDone(true); announce(t('common.copied')); setTimeout(() => setDone(false), 3000); };
  return <button type="button" onClick={() => void copy()}>{done ? t('common.copied') : t('common.copy')}</button>;
}

const ICONS = {
  star: 'm12 3.5 2.6 5.4 5.9.8-4.3 4.1 1 5.9L12 16.9l-5.2 2.8 1-5.9-4.3-4.1 5.9-.8z',
  add: 'M9.5 11.5a3.7 3.7 0 1 0 0-7.4 3.7 3.7 0 0 0 0 7.4ZM2.5 20c.4-3.6 3.2-5.6 7-5.6 2 0 3.7.5 5 1.5M18.5 14v7M15 17.5h7',
};
export function IconButton(p: { icon: keyof typeof ICONS; label: string; onClick: () => void; pressed?: boolean }) {
  return <button type="button" className="icon-button" aria-label={p.label} title={p.label} aria-pressed={p.pressed} onClick={p.onClick}><svg viewBox="0 0 24 24" width="22" height="22" aria-hidden="true"><path d={ICONS[p.icon]} /></svg></button>;
}

export const LevelText = ({ level }: { level: Level }) => <><LevelIcon level={level} /> <strong>{t(`level.${level}`)}</strong> – {t(`level.${level}_short`)}</>;
/** Postcard, letter, sealed letter: the shape differs, not only the colour. */
export function LevelIcon({ level }: { level: string }) {
  return (
    <svg className={`level ${level}`} viewBox="0 0 28 20" width="28" height="20" aria-hidden="true">
      <rect x="1.5" y="1.5" width="25" height="17" rx="1.5" />
      {level === 'open' ? <path d="M14 5v10M17 8h6M17 11h6M17 14h4" /> : <path d="m2 3 12 9L26 3" />}
      {level === 'confidential' && <circle cx="14" cy="12" r="4.2" />}
    </svg>
  );
}
