// Connects the interface with the worker and holds what is on screen.
import { useSyncExternalStore } from 'react';
import { errorText, isLang, language, setLanguage, t } from './i18n';
import { setLock } from './device';
import { applyBrand, applyTheme, theme } from './theme';
import type { Attachment, Backup, Card, CardEntry, Change, Content, Device, EarlierKeys, MyCard, Notice, Me, NewChannel, Person, Privacy, Profile, SearchResult, SecretKind, ServerInfo, Snapshot, StorageFacts, Timeline, Method } from './types';
import type { RelayClient } from './wasm/relay.js';
import type { Failure, Reply, Request } from './worker';
// oxlint-disable-next-line import/default
import workerUrl from './worker?worker&url';

interface Calls {
  resume(): boolean;
  login(base: string, username: string, kind: SecretKind, value: string | Uint8Array, totp: string | undefined, device: string): boolean;
  register(base: string, username: string, name: string, password: string, invite: string | undefined, device: string, org: boolean, language: string): string;
  server_info(base: string): ServerInfo;
  sign_in_methods(base: string, username: string): Method[];
  reset_account(base: string, username: string, code: string, totp: string | undefined, password: string, device: string, org: boolean): string;
  /** After a theft: new keys for everything. Answers with the new recovery code. */
  new_identity(kind: SecretKind, proof: string | Uint8Array, totp: string | undefined, password: string, device: string, org: boolean): string;
  /** `[user name, secret]` */
  read_key_file(text: string, passphrase: string | undefined): [string, Uint8Array];
  request_password_code(base: string, username: string): void;
  notices(reading: string | undefined): Notice[];
  earlier_keys(): EarlierKeys[];
  snapshot(): Snapshot;
  timeline(channel: string): Timeline;
  send(channel: string, c: Content): string;
  create_channel(c: NewChannel): string;
  welcome(language: string, again: boolean): string;
  my_card(): MyCard | undefined;
  save_card(card: Card, published: boolean): MyCard;
  delete_card(): void;
  card_of(user: string): CardEntry | undefined;
  /** The card as a file for address books. */
  vcard(card: CardEntry): { name: string; text: string };
  /** The channel with all cards. Whoever opens it joins it. */
  community(): string;
  update_channel(channel: string, u: Partial<{ name: string; topic: string; archived: boolean; retention_days: number | null; newcomers: boolean; federated: boolean }>): void;
  upload(channel: string, name: string, mime: string, alt: string | undefined, data: Uint8Array, original: boolean): Attachment;
  download(channel: string, a: Attachment): Uint8Array;
  /** Like `download`, for showing it: refuses what could stop the page. */
  view(channel: string, a: Attachment): Uint8Array;
  /** Whether place, time and device can be taken out. `kept`: they may be in there and have to stay. */
  can_clean(data: Uint8Array): 'clean' | 'kept' | 'unknown';
  make_lock(code: string): string;
  check_lock(kept: string, code: string): boolean;
  /** How long to wait after this many wrong codes, in seconds. */
  lock_pause(wrong: number): number;
  set_privacy(c: Partial<Privacy>): void;
  look_up(user: string): Profile;
  storage_facts(): StorageFacts;
  /** `false`: the conversation opens as soon as the other server answers. */
  accept_request(channel: string): boolean;
  search(q: string, archive: boolean): SearchResult[];
  change_prefs(c: Change): void;
  picture(user: string, avatar: string): { mime: string; data: Uint8Array };
  backup(channel: string, files: boolean): Backup;
  person(user: string): Person;
  comparison(channel: string): { number: string; at: string } | null;
  devices(): Device[];
}
type Rest = 'poll' | 'settle_doubts' | 'load_thread' | 'set_avatar' | 'join' | 'delete_channel' | 'load_older' | 'mark_read' | 'typing' | 'delete' | 'report' | 'report_person' | 'block' | 'decline_request' | 'note_seen' | 'confirm_again' | 'rename_device' | 'set_open' | 'add_member' | 'remove_member' | 'set_role' | 'mark_verified' | 'accept_new_identity'
  | 'change_password' | 'change_password_by_mail' | 'set_mail_address' | 'new_key_file' | 'proof' | 'open_earlier_keys' | 'add_members' | 'readmit' | 'accept_readers' | 'renew_encryption' | 'new_recovery_code' | 'add_passkey' | 'disable_totp' | 'allow_org_recovery' | 'remove_device' | 'logout' | 'erase_account' | 'api';
type Async<F> = F extends (...a: infer A) => infer R ? (...a: A) => Promise<Awaited<R>> : never;
export type Core = { [K in keyof Calls]: Async<Calls[K]> } & { [K in Rest]: Async<RelayClient[K]> };

/** A file to send. `original`: with everything that is in it, such as the place of a photo. */
export interface Added { file: File; alt: string; original?: boolean }
/** A message on its way. It stays here with its error if it could not be sent. */
export interface Outgoing {
  channel: string; text: string; mentions: string[]; reply_to?: string | undefined;
  files: Added[];
  /** Which file is being encrypted and uploaded. */
  uploading?: string; error?: string;
}
export interface State {
  phase: 'loading' | 'elsewhere' | 'broken' | 'out' | 'in';
  online: boolean;
  snapshot?: Snapshot;
  me?: Me;
  current?: string;
  timeline?: Timeline;
  /** Shown at once while a message is being encrypted and sent. */
  pending: Outgoing[];
  /** Set after registration until the person has written the code down. */
  code?: string;
}

let state: State = { phase: 'loading', online: true, pending: [] };
const listeners = new Set<() => void>();
export function set(change: Partial<State>) {
  state = { ...state, ...change };
  for (const l of listeners) l();
}
export const get = () => state;
export const useRelay = () => useSyncExternalStore((l) => { listeners.add(l); return () => listeners.delete(l); }, get);

export const base = () => location.origin;
/**
 * The server sees this name, so it does not tell which browser and system somebody uses. Whoever
 * has several devices of a kind gives them names of their own.
 */
export const deviceName = (ua = navigator.userAgent): string => t(/iPad|Tablet|Android(?!.*Mobile)/.test(ua) ? 'device.tablet' : /Mobile|iPhone|Android/.test(ua) ? 'device.phone' : 'device.computer');

let worker: Worker | undefined;
let next = 0;
const waiting = new Map<number, { ok: (v: never) => void; no: (e: Failure) => void }>();
function call(fn: string, args: unknown[]): Promise<unknown> {
  return new Promise((ok, no) => {
    if (!worker) return no({ code: 'unknown', message: 'stopped' });
    const id = next++;
    waiting.set(id, { ok, no });
    worker.postMessage({ id, fn, args } satisfies Request);
  });
}
export const core = new Proxy({}, { get: (_, fn: string) => (...args: unknown[]) => call(fn, args) }) as Core;

interface Policy { createScriptURL(u: string): string }
declare global { interface Window { trustedTypes?: { createPolicy(n: string, r: Policy): Policy } } }
let policy: Policy | undefined;
function startWorker() {
  // The only script address this page ever creates is that of its own worker.
  policy ??= window.trustedTypes?.createPolicy('relay', { createScriptURL: (u) => { if (u !== workerUrl) throw new TypeError(u); return u; } });
  worker = new Worker(policy ? policy.createScriptURL(workerUrl) : workerUrl, { type: 'module' });
  worker.addEventListener('message', (m: MessageEvent<Reply>) => {
    const r = m.data;
    if ('event' in r) {
      if (r.event === 'changed') refresh().catch((e: Failure) => { if (e.code !== 'unauthorized') throw e; }); // signed out meanwhile
      else if (r.event === 'online') set({ online: r.online });
      else signedOut();
      return;
    }
    const w = waiting.get(r.id);
    waiting.delete(r.id);
    if ('error' in r) w?.no(r.error); else w?.ok(r.value as never);
  });
  worker.addEventListener('error', () => set({ phase: 'broken' }));
}
function stopWorker() {
  worker?.terminate();
  worker = undefined;
  for (const w of waiting.values()) w.no({ code: 'unknown', message: 'stopped' });
  waiting.clear();
}

/** Only one tab may use the keys: two would overwrite each other's encryption state. */
export function boot(steal = false) {
  set({ phase: 'loading' });
  const run = async () => {
    try {
      startWorker();
      if (await core.resume()) await signedIn(); else set({ phase: 'out' });
    } catch (e) {
      console.error(e);
      set({ phase: 'broken' });
      return;
    }
    await new Promise(() => {}); // keeps the lock until the tab closes
  };
  // After a reload the old page may need a moment to give the lock back, so wait a little for it.
  navigator.locks.request('relay', steal ? { steal: true } : { signal: AbortSignal.timeout(2000) }, run).catch(() => {
    stopWorker();
    set({ phase: 'elsewhere', snapshot: undefined, timeline: undefined });
  });
}

export async function signedIn() {
  await refresh();
  set({ phase: 'in' });
  void loadMe();
}
export async function loadMe() {
  try { set({ me: await core.api('GET', '/v1/me', undefined) as Me }); } catch { /* offline: tried again when settings open */ }
}
export function signedOut() {
  // The app lock belongs to this sign-in.
  setLock(null);
  set({ phase: 'out', snapshot: undefined, timeline: undefined, current: undefined, me: undefined, code: undefined, pending: [] });
}

/** Colours and language chosen on another device. */
function follow({ prefs, server }: Snapshot) {
  applyBrand(server);
  const { theme: look, language: lang } = prefs;
  if ((look === 'auto' || look === 'light' || look === 'dark') && look !== theme()) applyTheme(look);
  if (isLang(lang) && lang !== language()) void setLanguage(lang).then(() => set({}), () => {});
}
export const prefer = (c: Change) => act(core.change_prefs(c));

let again = false;
let busy = false;
let running = Promise.resolve();
/** Reads the newest state. Calls during a run are combined into one more run, and wait for it. */
export function refresh(): Promise<void> {
  if (busy) again = true; else { busy = true; running = read(); }
  return running;
}
async function read() {
  try {
    do {
      again = false;
      const asked = state.current;
      const snapshot = await core.snapshot();
      follow(snapshot);
      const current = snapshot.channels.some((c) => c.id === asked) ? asked : undefined;
      const timeline = current ? await core.timeline(current) : undefined;
      // What was opened meanwhile may be too new for this snapshot. That does not mean it is gone.
      if (state.current === asked) set({ snapshot, current, timeline }); else again = true;
    } while (again);
  } finally {
    busy = false;
  }
}

export async function open(channel: string | undefined) {
  set({ current: channel, timeline: undefined });
  if (channel) await refresh();
}
/** Opens the conversation with the welcome bot. `again`: it repeats its first message. */
export const askBot = async (again = false) => open(await core.welcome(language(), again));
/** Runs an action and then shows its result. */
export async function act<T>(p: Promise<T>): Promise<T> {
  const r = await p;
  await refresh();
  return r;
}
export async function post(m: Outgoing) {
  let entry = { ...m, error: undefined } as Outgoing;
  const update = (change: Partial<Outgoing>) => {
    const next = { ...entry, ...change };
    set({ pending: state.pending.map((p) => (p === entry ? next : p)) });
    entry = next;
  };
  set({ pending: [...state.pending.filter((p) => p !== m), entry] });
  try {
    const attachments: Attachment[] = [];
    for (const f of m.files) {
      update({ uploading: f.file.name });
      attachments.push(await core.upload(m.channel, f.file.name, f.file.type || 'application/octet-stream', f.alt || undefined, new Uint8Array(await f.file.arrayBuffer()), !!f.original));
    }
    await act(core.send(m.channel, { type: 'text', body: m.text, mentions: m.mentions, attachments, ...(m.reply_to && { reply_to: m.reply_to }) }));
    discard(entry);
  } catch (e) {
    update({ error: errorText(e), uploading: '' });
  }
}
export const discard = (m: Outgoing) => set({ pending: state.pending.filter((p) => p !== m) });
/** Loads history until a certain message is there. */
export async function openAt(channel: string, message: string) {
  await open(channel);
  while (state.current === channel && state.timeline?.has_older && !state.timeline.messages.some((m) => m.id === message)) {
    await act(core.load_older(channel));
  }
  requestAnimationFrame(() => {
    const m = document.getElementById(`m-${message}`);
    m?.scrollIntoView({ block: 'center' });
    m?.focus();
  });
}
