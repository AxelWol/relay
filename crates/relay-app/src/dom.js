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
export function relay_focus(id) { document.getElementById(id)?.focus({ preventScroll: true }); }
export function relay_to(id) {
  requestAnimationFrame(() => {
    const e = document.getElementById(id);
    e?.scrollIntoView({ block: 'center' });
    e?.focus({ preventScroll: true });
  });
}
export function relay_end(id) { const e = document.getElementById(id); if (e) e.scrollTop = e.scrollHeight; }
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
export function relay_title(text) { document.title = text; }
export function relay_copy(text) { navigator.clipboard?.writeText(text); }
export function relay_print() { print(); }
export function relay_keys() {
  // Enter sends. The new line has to be stopped here, before the text field sees it.
  addEventListener('keydown', (e) => {
    if (e.key === 'Enter' && !e.shiftKey && !e.isComposing && e.target.matches?.('.composer textarea')) { e.preventDefault(); e.target.form?.requestSubmit(); }
    if ((e.ctrlKey || e.metaKey) && e.key === 'k') { e.preventDefault(); document.querySelector('[aria-keyshortcuts="Control+K"]')?.click(); }
  });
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
