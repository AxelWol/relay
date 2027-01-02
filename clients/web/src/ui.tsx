// Small building blocks: fields, dialogs, announcements.
import icons from '../../../design/icons.json' with { type: 'json' };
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
  /** What the box says that makes a secret readable. */
  reveal?: string;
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
      {secret && <Check label={p.reveal ?? t('auth.show_password')} checked={show} onChange={setShow} />}
    </div>
  );
}
/** For a text of several lines. */
export function LongField(p: { label: string; hint?: string; value: string; onChange: (v: string) => void; optional?: boolean; max: number }) {
  const id = useId();
  return (
    <div className="field">
      <label htmlFor={id}>{p.label}{p.optional && <span className="quiet"> ({t('common.optional')})</span>}</label>
      {p.hint && <p className="hint" id={`${id}h`}>{p.hint}</p>}
      <textarea id={id} rows={5} value={p.value} maxLength={p.max} onChange={(e) => p.onChange(e.target.value)} aria-describedby={p.hint ? `${id}h` : undefined} />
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

export type IconName = keyof typeof icons;
/** Decoration: what it means is said by the text or the label beside it. */
export const Icon = ({ name, size = 20 }: { name: IconName; size?: number }) => <svg className="icon" viewBox="0 0 24 24" width={size} height={size} aria-hidden="true"><path d={icons[name]} /></svg>;

/** Things that belong together, in one frame under one heading. `top`: in a dialog without areas. */
export function Group({ title, text, top, children }: { title?: string | undefined; text?: string; top?: boolean; children: ReactNode }) {
  const H = top ? 'h3' : 'h4';
  return (
    <section className="group">
      {title && <H>{title}</H>}
      {text && <p className="hint">{text}</p>}
      <div className="box">{children}</div>
    </section>
  );
}
/** One line of a group: what it is, how it stands, and at the right what can be done about it. What that opens is below. */
export function Line(p: { title?: ReactNode; text?: ReactNode; note?: string | undefined; action?: ReactNode; children?: ReactNode }) {
  return (
    <div className="line">
      <div className="grow">
        {p.title && <strong>{p.title}</strong>}
        {p.text && <p className={p.title ? 'quiet small' : undefined}>{p.text}</p>}
        <p role="status" className="done">{p.note}</p>
      </div>
      {p.action}
      {p.children && <div className="opened">{p.children}</div>}
    </div>
  );
}
/** A button for something new, and below it the form, as long as it is needed. */
export function Adder({ label, children }: { label: string; children: (close: () => void) => ReactNode }) {
  const [open, setOpen] = useState(false);
  const [done, setDone] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  // The form disappears once it is done: go on at its button, and say that it worked.
  useEffect(() => { if (done) button.current?.focus(); }, [done]);
  return (
    <>
      <button ref={button} className="with-icon" aria-expanded={open} onClick={() => { setDone(false); setOpen(!open); }}><Icon name="plus" />{label}</button>
      <p role="status" className="sr">{done && t('common.saved')}</p>
      {open && <div className="adding">{children(() => { setOpen(false); setDone(true); })}</div>}
    </>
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

export function Form(p: {
  task: Task; onSubmit: () => Promise<unknown>; children: ReactNode; submit: string; danger?: boolean; extra?: ReactNode; working?: string; saved?: boolean;
  /** `stick`: in long forms the button stays in sight. `inline`: one field and its button side by side. */
  look?: 'stick' | 'inline';
}) {
  const go = (e: FormEvent) => { e.preventDefault(); if (!p.task.busy) void p.task.run(p.onSubmit); };
  return (
    <form className={p.look} onSubmit={go}>
      {p.children}
      <div className="end">
        <Problem text={p.task.error} />
        <p role="status" className="hint">{p.task.busy ? p.working ?? t('common.working') : p.saved ? t('common.saved') : ''}</p>
        <div className="buttons">
          <button className={p.danger ? 'danger' : 'primary'} aria-disabled={p.task.busy}>{p.submit}</button>
          {p.extra}
        </div>
      </div>
    </form>
  );
}

/** The browser's own dialog keeps the focus inside, closes with Escape and gives the focus back. */
export function Dialog(p: { title: string; onClose: () => void; children: ReactNode; look?: string | undefined; lead?: ReactNode; onEscape?: (() => void) | undefined }) {
  const ref = useRef<HTMLDialogElement>(null);
  const id = useId();
  // React also passes on what happens in a dialog inside this one: that is not meant here.
  // Layout effects: open before fields inside ask for the focus, close while still in the page so
  // that the browser can give the focus back.
  useLayoutEffect(() => {
    const d = ref.current;
    if (d && !d.open) d.showModal();
    return () => d?.close();
  }, []);
  return (
    <dialog ref={ref} className={p.look} aria-labelledby={id} onClose={(e) => { if (e.target === ref.current) p.onClose(); }} onCancel={(e) => { if (e.target !== ref.current) return; e.preventDefault(); (p.onEscape ?? p.onClose)(); }}>
      <header>
        {p.lead}
        <h2 id={id} className="grow">{p.title}</h2>
        <CloseButton onClick={p.onClose} />
      </header>
      {p.children}
    </dialog>
  );
}
export const CloseButton = ({ onClick }: { onClick: () => void }) => <button type="button" className="icon-button" data-do="close" aria-label={t('common.close')} title={t('common.close')} onClick={onClick}><Icon name="close" size={22} /></button>;

/** One area of `Panes`. Its icon has the same name. `apart`: begins a new group in the list. */
export interface Area<A> { id: A; label: string; apart?: boolean }
/**
 * A dialog with several areas: their names at the left, the chosen one beside them. On phones the
 * names are behind a button at the top, and cover the area while somebody chooses.
 */
export function Panes<A extends IconName>(p: { title: string; areas: Area<A>[]; area: A; onArea: (a: A) => void; onClose: () => void; children: ReactNode }) {
  const [menu, setMenu] = useState(false);
  const id = useId();
  const head = useRef<HTMLHeadingElement>(null);
  const moved = useRef(false);
  // The pressed button disappears with the list: go on at the heading of what was chosen.
  useLayoutEffect(() => { if (moved.current) head.current?.focus(); moved.current = false; }, [menu, p.area]);
  const choose = (a: A) => { moved.current = menu; setMenu(false); p.onArea(a); };
  const lead = <button type="button" className="icon-button burger" aria-expanded={menu} aria-controls={id} aria-label={t('admin.areas')} title={t('admin.areas')} onClick={() => setMenu(!menu)}><Icon name="menu" size={22} /></button>;
  return (
    <Dialog title={p.title} onClose={p.onClose} look={menu ? 'panes unfolded' : 'panes'} lead={lead} onEscape={menu ? () => setMenu(false) : undefined}>
      <nav id={id} aria-label={t('admin.areas')}>
        <ul>{p.areas.map((a) => <li key={a.id} className={a.apart ? 'apart' : undefined}><button type="button" aria-current={a.id === p.area ? 'page' : undefined} onClick={() => choose(a.id)}><Icon name={a.id} />{a.label}</button></li>)}</ul>
      </nav>
      <div className="pane" key={p.area}>
        <h3 ref={head} tabIndex={-1}>{p.areas.find((a) => a.id === p.area)?.label}</h3>
        {p.children}
      </div>
    </Dialog>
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

export function IconButton(p: { icon: IconName; label: string; onClick: () => void; pressed?: boolean; final?: boolean }) {
  return <button type="button" className={p.final ? 'icon-button final' : 'icon-button'} aria-label={p.label} title={p.label} aria-pressed={p.pressed} onClick={p.onClick}><Icon name={p.icon} size={22} /></button>;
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
