import { useCallback, useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { relay_pdf_close, relay_pdf_open, relay_pdf_page, relay_pdf_text, relay_viewer_closed, relay_viewer_do, relay_viewer_go, relay_viewer_open, relay_wifi } from '../../../crates/relay-app/src/media.js';
import { errorText, size, t } from './i18n';
import { core, get } from './relay';
import { type Attachment, INLINE, type Message } from './types';

/** Larger files are loaded only when somebody asks for them. */
export const AUTO = 10_000_000;
/** Whether a file loads by itself: not too large, and from people the person trusts with that. */
export function loads(a: Attachment, trusted: boolean): boolean {
  const when = get().snapshot?.prefs.media ?? 'contacts';
  return a.size < AUTO && (when === 'always' || (when === 'wifi' ? relay_wifi() : when === 'contacts' && trusted));
}
export type Kind = 'image' | 'video' | 'pdf';
export function kindOf(a: Attachment): Kind | undefined {
  if (a.mime === 'application/pdf') return 'pdf';
  const [k] = a.mime.split('/');
  return INLINE.has(a.mime) && (k === 'image' || k === 'video') ? k : undefined;
}
const describe = (a: Attachment) => a.alt || a.name;

export async function blobUrl(channel: string, a: Attachment): Promise<string> {
  return toUrl(await core.view(channel, a), a);
}
function toUrl(data: Uint8Array, a: Attachment): string {
  // Types that could carry scripts never get their real type, so they cannot run here.
  return URL.createObjectURL(new Blob([data as Uint8Array<ArrayBuffer>], { type: INLINE.has(a.mime) ? a.mime : 'application/octet-stream' }));
}
export async function saveFile(channel: string, a: Attachment, have?: string) {
  const u = have ?? toUrl(await core.download(channel, a), a);
  const link = document.createElement('a');
  link.href = u;
  link.download = a.name;
  link.click();
  if (!have) setTimeout(() => URL.revokeObjectURL(u), 60_000);
}

// Thumbnail and preview share one decrypted copy, which goes away soon after nobody shows it.
interface Loaded { url?: string; pdf?: { id: number; ratios: number[] } }
interface Entry { data: Promise<Loaded>; users: number; end?: ReturnType<typeof setTimeout> }
const cache = new Map<string, Entry>();
async function load(channel: string, a: Attachment): Promise<Loaded> {
  if (kindOf(a) !== 'pdf') return { url: await blobUrl(channel, a) };
  const [id = 0, ...ratios] = await relay_pdf_open(await core.view(channel, a));
  return { pdf: { id, ratios } };
}
function take(channel: string, a: Attachment): Entry {
  let e = cache.get(a.blob);
  if (!e) {
    e = { data: load(channel, a), users: 0 };
    e.data.catch(() => cache.delete(a.blob));
    cache.set(a.blob, e);
  }
  clearTimeout(e.end);
  e.users += 1;
  return e;
}
function release(blob: string, e: Entry) {
  e.users -= 1;
  if (e.users) return;
  e.end = setTimeout(() => {
    if (cache.get(blob) === e) cache.delete(blob);
    void e.data.then((d) => { if (d.url) URL.revokeObjectURL(d.url); if (d.pdf) relay_pdf_close(d.pdf.id); }, () => {});
  }, 10_000);
}
function useMedia(channel: string, a: Attachment, on: boolean) {
  const [got, setGot] = useState<{ blob: string; data?: Loaded; error?: string }>();
  const file = useRef(a);
  const { blob } = a;
  useEffect(() => {
    if (!on) return;
    let gone = false;
    const e = take(channel, file.current);
    e.data.then((data) => { if (!gone) setGot({ blob, data }); }, (x: unknown) => { if (!gone) setGot({ blob, error: file.current.mime === 'application/pdf' && x instanceof Error ? t('media.unreadable') : errorText(x) }); });
    return () => { gone = true; release(blob, e); };
  }, [channel, blob, on]);
  return on && got?.blob === blob ? got : undefined;
}
/** The picture of one page. Sharper ones are made only when the window grows. */
function usePage(pdf: Loaded['pdf'], page: number, width: number) {
  const [url, setUrl] = useState<string>();
  const [bad, setBad] = useState(false);
  const id = pdf?.id;
  useEffect(() => {
    if (id === undefined || !width) return;
    let mine: string | undefined;
    let gone = false;
    relay_pdf_page(id, page, width).then((u) => { if (gone) URL.revokeObjectURL(u); else { mine = u; setUrl(u); setBad(false); } }, () => { if (!gone) setBad(true); });
    // The old picture stays until the new one is there; only then its memory is given back.
    return () => { gone = true; const old = mine; if (old) setTimeout(() => URL.revokeObjectURL(old), 5000); };
  }, [id, page, width]);
  return { url, bad };
}

export function Thumb({ channel, a, kind, auto, onOpen }: { channel: string; a: Attachment; kind: Kind; auto: boolean; onOpen: () => void }) {
  // Once it was opened large, the small picture is there as well.
  const [asked, setAsked] = useState(false);
  const on = auto || (asked && a.size < AUTO);
  const got = useMedia(channel, a, on);
  const page = usePage(got?.data?.pdf, 0, kind === 'pdf' ? 400 : 0);
  const [broken, setBroken] = useState(false);
  const bad = () => setBroken(true);
  const url = broken ? undefined : kind === 'pdf' ? page.url : got?.data?.url;
  const problem = got?.error ?? (broken || page.bad ? t('media.unreadable') : undefined);
  const pages = got?.data?.pdf?.ratios.length;
  return (
    <button className={`thumb ${kind}`} aria-haspopup="dialog" onClick={() => { setAsked(true); onOpen(); }}>
      <span className="sr">{t('media.open', { what: t(`media.${kind}`), name: describe(a) })}</span>
      {url && kind !== 'video' && <img src={url} alt="" onError={bad} />}
      {/* A moment after the start: some browsers show nothing before. */}
      {url && kind === 'video' && <video src={`${url}#t=0.1`} muted playsInline preload="metadata" tabIndex={-1} aria-hidden="true" onError={bad} />}
      {!url && <span className="tile"> {problem ?? (on ? t('media.loading') : t('media.wait', { name: a.name, size: size(a.size) }))}</span>}
      {kind !== 'image' && <span className="kind"> {kind === 'video' ? <><span aria-hidden="true">▶ </span>{t('media.video')}</> : pages ? t('media.pages', { n: pages }) : 'PDF'}</span>}
    </button>
  );
}

export interface Item { key: string; a: Attachment; kind: Kind; auto: boolean }
/** Everything in the conversation that can be shown large, in the order of the messages. */
export function gather(messages: Message[]): Item[] {
  return messages.filter((m) => !m.hidden && (m.state === 'ok' || m.state === 'identity_changed')).flatMap((m) =>
    m.attachments.flatMap((a, i) => { const kind = kindOf(a); return kind ? [{ key: `${m.id}/${i}`, a, kind, auto: loads(a, m.trusted) }] : []; }));
}

const STEPS = [800, 1600, 3200];
interface SlideProps { channel: string; item: Item; page: number; near: boolean; here: boolean; room: { w: number; h: number }; label: string; onPages: (key: string, n: number) => void }
function Slide({ channel, item: { key, a, kind, auto }, page, near, here, room, label, onPages }: SlideProps) {
  const [asked, setAsked] = useState(false);
  const got = useMedia(channel, a, near && (here || asked || auto));
  const pdf = got?.data?.pdf;
  const ratio = pdf?.ratios[page] ?? 1;
  const need = Math.min(room.w, room.h * ratio) * 2;
  const pic = usePage(near ? pdf : undefined, page, kind === 'pdf' && need ? STEPS.find((s) => s >= need) ?? 3200 : 0);
  const [text, setText] = useState<string>();
  useEffect(() => { if (pdf) onPages(key, pdf.ratios.length); }, [pdf, key, onPages]);
  useEffect(() => { if (here && pdf && text === undefined) relay_pdf_text(pdf.id, page).then(setText, () => {}); }, [here, pdf, page, text]);
  useEffect(() => { if (here) setAsked(true); }, [here]);
  const [broken, setBroken] = useState(false);
  const bad = () => setBroken(true);
  const url = broken ? undefined : kind === 'pdf' ? pic.url : got?.data?.url;
  const problem = got?.error ?? (broken || pic.bad ? t('media.unreadable') : undefined);
  return (
    <section className="slide" aria-label={label}>
      {near && url && kind !== 'video' && <img src={url} alt={kind === 'pdf' ? label : a.alt || t('file.no_alt', { name: a.name })} onError={bad} />}
      {/* The sender's description stands in for captions, which nobody writes for a chat video. */}
      {/* oxlint-disable-next-line jsx-a11y/media-has-caption */}
      {near && url && kind === 'video' && <video src={url} controls playsInline aria-label={describe(a)} onError={bad} />}
      {kind === 'pdf' && here && text !== undefined && <p className="sr">{text || t('media.no_text')}</p>}
      {near && !url && <p role={here ? (problem ? 'alert' : 'status') : undefined}>{problem ?? t('media.loading')}</p>}
    </section>
  );
}

export function Viewer({ channel, items, start, onClose }: { channel: string; items: Item[]; start: { key: string }; onClose: () => void }) {
  const id = useId();
  const slides = useRef<HTMLDivElement>(null);
  const [pages, setPages] = useState<Record<string, number>>({});
  const [at, setAt] = useState({ key: start.key, page: 0 });
  const [full, setFull] = useState(false);
  const [room, setRoom] = useState({ w: 0, h: 0 });
  const list = useMemo(() => items.flatMap((item) => Array.from({ length: pages[item.key] ?? 1 }, (_, page) => ({ item, page }))), [items, pages]);
  const found = list.findIndex((s) => s.item.key === at.key && s.page === at.page);
  const index = Math.max(found, 0);
  const now = list[index];

  useLayoutEffect(() => { relay_viewer_open(id); return () => relay_viewer_closed(id); }, [id]);
  useEffect(() => setAt({ key: start.key, page: 0 }), [start]);
  // A file that turns out to have pages, new messages or another size: stay at what is shown.
  useLayoutEffect(() => relay_viewer_go(id, index), [id, index, list.length, room]);
  useEffect(() => {
    const s = slides.current;
    if (!s) return;
    const o = new ResizeObserver(() => setRoom({ w: s.clientWidth, h: s.clientHeight }));
    o.observe(s);
    return () => o.disconnect();
  }, []);
  const onPages = useCallback((key: string, n: number) => setPages((p) => (p[key] === n ? p : { ...p, [key]: n })), []);
  if (!now) return null;

  const show = (i: number) => { const s = list[i]; if (s) setAt({ key: s.item.key, page: s.page }); };
  const place = (i: number) => {
    const s = list[i];
    if (!s) return '';
    const n = pages[s.item.key] ?? 1;
    return `${describe(s.item.a)}${s.item.kind === 'pdf' && n > 1 ? `, ${t('media.page', { n: s.page + 1, total: n })}` : ''}`;
  };
  const button = (what: string, sign: string, label: string, act: () => void, more: object = {}) =>
    <button className="plain" data-do={what} aria-label={label} title={label} onClick={act} {...more}><span aria-hidden="true">{sign}</span></button>;
  return (
    <dialog ref={(d) => { if (d) { if (full) d.dataset['full'] = ''; else delete d.dataset['full']; } }} id={id} className="viewer" aria-label={t('media.viewer')}>
      <header>
        <p role="status" className="grow"><strong>{place(index)}</strong> <span className="quiet">{t('media.where', { n: items.indexOf(now.item) + 1, total: items.length })}</span></p>
        <div className="tools">
          {button('prev', '↑', t('media.prev'), () => show(index - 1), { 'aria-disabled': index === 0 })}
          {button('next', '↓', t('media.next'), () => show(index + 1), { 'aria-disabled': index === list.length - 1 })}
          <span className="sizes">
            {!full && button('smaller', '−', t('media.smaller'), () => relay_viewer_do(id, 'smaller'))}
            {!full && button('larger', '+', t('media.larger'), () => relay_viewer_do(id, 'larger'))}
            {!full && button('side', '⇄', t('media.side'), () => relay_viewer_do(id, 'side'))}
            {button('full', '⤢', t('media.full'), () => setFull(!full), { 'aria-pressed': full })}
          </span>
          <button className="plain" onClick={() => void saveFile(channel, now.item.a).catch(() => {})}>{t('common.save')}</button>
          <button className="plain" data-do="close" onClick={onClose}>{t('common.close')}</button>
        </div>
      </header>
      <div ref={slides} className="slides" role="region" aria-label={t('media.viewer')} tabIndex={0}
        onScroll={(e) => { const s = e.currentTarget; const i = Math.round(s.scrollTop / s.clientHeight); if (s.clientHeight === room.h && Math.abs(s.scrollTop - i * s.clientHeight) < 2 && i !== index) show(i); }}>
        {list.map((s, i) => (
          <Slide key={`${s.item.key}#${s.page}`} channel={channel} item={s.item} page={s.page} near={Math.abs(i - index) <= 1} here={i === index} room={room} label={place(i)} onPages={onPages} />
        ))}
      </div>
    </dialog>
  );
}
