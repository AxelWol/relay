// What an interface needs from the browser and Rust cannot reach. The web version imports these
// functions, the installed apps load the same file into their window.
const from = [];

export function relay_show(id) {
  const d = document.getElementById(id);
  if (!d || d.open) return;
  from.push(document.activeElement);
  d.showModal();
  d.querySelector('[data-focus]')?.focus();
}
export function relay_closed() {
  // Give the focus back to the button that opened the dialog, unless something newer took it.
  const e = from.pop();
  setTimeout(() => {
    const now = document.activeElement;
    if ((!now || now === document.body) && e?.isConnected) e.focus();
  }, 0);
}
/** What the back gesture of a phone does. Says whether there was anything to go back from. */
export function relay_back() {
  const menu = document.querySelector('.menu');
  if (menu) { menu.dispatchEvent(new Event('cancel')); return true; }
  const dialog = [...document.querySelectorAll('dialog[open]')].at(-1);
  const button = dialog
    // The names of the areas of a dialog cover it: first they go.
    ? dialog.querySelector('.unfolded > header > .burger') ?? dialog.querySelector('[data-do="close"]')
    : [...document.querySelectorAll('.app .only-small')].find((b) => b.offsetParent);
  button?.click();
  return !!button;
}
export function relay_focus(id) { document.getElementById(id)?.focus({ preventScroll: true }); }
/** To the heading of an area, as soon as it is there: the list of areas covers it until then. */
export function relay_head(id, tries = 30) {
  const e = document.getElementById(id);
  e?.focus();
  if (tries && (!e || document.activeElement !== e)) requestAnimationFrame(() => relay_head(id, tries - 1));
}
/** If what had the focus is gone, as with a line that was removed: on at the heading of the area. */
export function relay_lost(tries = 30) {
  if (!document.activeElement?.closest('dialog')) document.querySelector('dialog[open] > .pane > h3')?.focus();
  else if (tries) requestAnimationFrame(() => relay_lost(tries - 1));
}
/** The app changes the text of a field. What somebody wrote behind `old` in the meantime stays. */
export function relay_fill(id, old, value) {
  const e = document.getElementById(id);
  if (!e) return;
  const more = old && e.value !== old && e.value.startsWith(old) ? e.value.slice(old.length) : '';
  const at = e.selectionStart;
  if (e.value !== value + more) e.value = value + more;
  if (value.length === old.length && typeof at === 'number') e.setSelectionRange(at, at);
  if (more) e.dispatchEvent(new Event('input', { bubbles: true }));
}
export function relay_to(id) {
  requestAnimationFrame(() => {
    const e = document.getElementById(id);
    e?.scrollIntoView({ block: 'center' });
    e?.focus({ preventScroll: true });
  });
}
export function relay_end(id) { const e = document.getElementById(id); if (e) e.scrollTop = e.scrollHeight; }
/** Where a conversation starts: at the first new message, unless everything new fits on the screen. */
export function relay_begin(id, mark) {
  const e = document.getElementById(id);
  if (!e) return;
  const top = (document.getElementById(mark)?.offsetTop ?? Infinity) - 8;
  e.scrollTop = top < e.scrollHeight - e.clientHeight - 60 ? top : e.scrollHeight;
  e.dispatchEvent(new Event('scroll'));
}
/** Keeps the place while older messages appear above it. */
export function relay_keep(id) {
  const e = document.getElementById(id);
  if (!e) return;
  const rest = e.scrollHeight - e.scrollTop;
  new MutationObserver((_, o) => { o.disconnect(); e.scrollTop = e.scrollHeight - rest; }).observe(e, { childList: true, subtree: true });
}
export function relay_look(lang, theme) {
  document.documentElement.lang = lang;
  document.documentElement.dataset.theme = theme;
}
/** The colour of the organisation. The server made it readable. */
export function relay_brand(light, dark, icon) {
  const root = document.documentElement.style;
  const ok = (c) => /^#[0-9a-f]{6}$/.test(c);
  if (ok(light) && ok(dark)) root.setProperty('--petrol', `light-dark(${light}, ${dark})`);
  else root.removeProperty('--petrol');
  const link = document.querySelector('link[rel="icon"]');
  if (link && icon) { link.setAttribute('href', icon); link.removeAttribute('type'); }
}
export function relay_title(text) { document.title = text; }
export function relay_copy(text) { navigator.clipboard?.writeText(text); }
export function relay_print() { print(); }
export function relay_keys() {
  addEventListener('keydown', (e) => {
    if ((e.ctrlKey || e.metaKey) && e.key === 'k') { e.preventDefault(); document.querySelector('[aria-keyshortcuts="Control+K"]')?.click(); }
  });
}
/** Tells the app something through a hidden field: that works the same in browsers and in windows. */
function tell(id, value) {
  const e = document.getElementById(id);
  if (!e) return;
  e.value = value;
  e.dispatchEvent(new Event('input', { bubbles: true }));
}
/** Only for the installed apps: what a function returns. */
export async function relay_answer(n, what) {
  let answer = '';
  try { answer = await what(); } catch { /* as if there were none */ }
  tell('window-answer', `${n} ${answer}`);
}
/** Tells the app that somebody uses it, at most every five seconds. */
export function relay_use() {
  let last = 0;
  for (const e of ['pointerdown', 'keydown']) addEventListener(e, () => { if (Date.now() - last > 5000) tell('window-use', String(last = Date.now())); }, true);
}
let covers = false;
const cover = () => { document.documentElement.toggleAttribute('data-cover', covers && (document.visibilityState === 'hidden' || !document.hasFocus())); };
/** Hides everything while the person works in another window. */
export function relay_cover(on) { covers = on === '1'; cover(); }
export function relay_watch() {
  let last;
  const now = () => {
    const s = document.visibilityState === 'hidden' ? 'hidden' : document.hasFocus() ? 'focus' : 'visible';
    cover();
    if (s !== last) tell('window-state', last = s);
  };
  addEventListener('focus', now);
  addEventListener('blur', now);
  document.addEventListener('visibilitychange', now);
  // From MainActivity.kt: the phone turned dark or light.
  addEventListener('relay-look', () => tell('window-state', last));
  now();
}
export function relay_notice_state() { return 'Notification' in window ? Notification.permission : ''; }
export async function relay_notice_ask() { return Notification.requestPermission(); }
export function relay_notice(title, body, channel) {
  try {
    const x = new Notification(title, { body, tag: channel });
    x.addEventListener('click', () => { window.focus(); tell('notice-open', channel); x.close(); });
  } catch { /* phones allow this only to installed pages */ }
}
export function relay_can_remember() { return 'PasswordCredential' in window; }
/** The browser asks, and keeps it in its own password store. */
export async function relay_remember(id, password) {
  try { await navigator.credentials.store(new PasswordCredential({ id, password })); } catch { /* not wanted */ }
}
export function relay_get(key) { try { return localStorage.getItem(key) ?? undefined; } catch { return undefined; } }
export function relay_set(key, value) { try { localStorage.setItem(key, value); } catch { /* private window */ } }
export function relay_languages() { return navigator.languages.join(','); }
export function relay_agent() { return navigator.userAgent; }
export function relay_origin() { return location.origin; }
export function relay_reload() { location.reload(); }
export function relay_invite() {
  const m = /[#&]invite=([\w-]+)/.exec(location.hash);
  if (m) history.replaceState(null, '', location.pathname);
  return m?.[1] ?? '';
}
export function relay_url(bytes, mime) { return URL.createObjectURL(new Blob([bytes], { type: mime })); }
export function relay_free(url) { URL.revokeObjectURL(url); }
/** The middle of a picture as a small JPEG, both as Base64. Empty if this is no picture. Drawing it
    again also removes the place and time it was taken. */
/** `what`: a `face` becomes a square, a `logo` keeps its shape and its holes. */
export async function relay_shrink(data, what) {
  const SIDE = 256;
  const draw = (g, b, ...at) => { g.imageSmoothingQuality = 'high'; g.drawImage(b, ...at); };
  try {
    // Like a picture on a page: that also turns photos the right way up and forgives small damage.
    const b = new Image();
    const bytes = Uint8Array.from(atob(data), (c) => c.codePointAt(0));
    // Drawings become pixels here: they could contain code.
    const svg = what === 'logo' && new TextDecoder().decode(bytes.subarray(0, 1000)).includes('<svg');
    b.src = URL.createObjectURL(new Blob([bytes], svg ? { type: 'image/svg+xml' } : {}));
    await b.decode();
    if (what === 'logo') {
      const [w, h] = [b.naturalWidth, b.naturalHeight];
      for (const height of w && h ? [160, 112, 80] : []) {
        const by = Math.min((height * 3.2) / w, height / h, svg ? Infinity : 1);
        const c = Object.assign(document.createElement('canvas'), { width: Math.max(1, Math.round(w * by)), height: Math.max(1, Math.round(h * by)) });
        draw(c.getContext('2d'), b, 0, 0, c.width, c.height);
        const out = c.toDataURL('image/png').split(',')[1];
        if (out.length <= 170_000) return out;
      }
      return '';
    }
    const s = Math.min(b.naturalWidth, b.naturalHeight);
    const c = Object.assign(document.createElement('canvas'), { width: SIDE, height: SIDE });
    const g = c.getContext('2d');
    // Paper behind pictures with holes.
    g.fillStyle = '#fff';
    g.fillRect(0, 0, SIDE, SIDE);
    draw(g, b, (b.naturalWidth - s) / 2, (b.naturalHeight - s) / 2, s, s, 0, 0, SIDE, SIDE);
    URL.revokeObjectURL(b.src);
    for (const quality of [0.88, 0.7, 0.5]) {
      const out = c.toDataURL('image/jpeg', quality).split(',')[1];
      if (out.length <= 170_000) return out;
    }
  } catch { /* no picture */ }
  return '';
}
export function relay_save_file(bytes, name) {
  const a = document.createElement('a');
  a.href = URL.createObjectURL(new Blob([bytes], { type: 'application/octet-stream' }));
  a.download = name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 60_000);
}
/** Only one tab may use the keys: two would overwrite each other's encryption state. */
export function relay_lock(steal, lost) {
  return new Promise((ok) => {
    navigator.locks.request('relay', steal ? { steal: true } : { signal: AbortSignal.timeout(2000) }, () => { ok(true); return new Promise(() => {}); })
      .catch(() => { ok(false); lost(); });
  });
}
