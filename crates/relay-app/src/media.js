// The preview window and the PDF pages in it. Both clients use this file.

/** Where the focus was before each window opened. */
const back = new Map();
const EDGE = 14;
const small = () => matchMedia('(max-width: 44rem)').matches;
const rem = () => Number.parseFloat(getComputedStyle(document.documentElement).fontSize) || 16;

function place(d, x, y, w, h) {
  w = Math.min(Math.max(w, 18 * rem()), innerWidth);
  h = Math.min(Math.max(h, 14 * rem()), innerHeight);
  // Set through the object model: style attributes are forbidden by the policy of the page.
  Object.assign(d.style, {
    left: `${Math.min(Math.max(x, 0), innerWidth - w)}px`, top: `${Math.min(Math.max(y, 0), innerHeight - h)}px`,
    width: `${w}px`, height: `${h}px`,
  });
}
const box = (d) => { const r = d.getBoundingClientRect(); return [r.x, r.y, r.width, r.height]; };

/** Which edges the pointer is on: left, top, right, bottom. */
function edges(d, e) {
  if (e.target !== d || small() || 'full' in d.dataset) return '';
  const [x, y, w, h] = box(d);
  // Corners reach a bit further than edges: they are harder to hit.
  const near = (a, b) => Math.abs(a - b) <= EDGE * 2;
  const on = (a, b) => Math.abs(a - b) <= EDGE;
  const l = on(e.clientX, x), r = on(e.clientX, x + w), t = on(e.clientY, y), b = on(e.clientY, y + h);
  return (t || ((l || r) && near(e.clientY, y)) ? 'n' : b || ((l || r) && near(e.clientY, y + h)) ? 's' : '')
    + (l || ((t || b) && near(e.clientX, x)) ? 'w' : r || ((t || b) && near(e.clientX, x + w)) ? 'e' : '');
}

/** Shows the dialog without blocking the page behind it. */
/** Whether loading costs nothing. Where the browser does not tell, only computers count as such. */
export function relay_wifi() {
  const c = navigator.connection;
  if (c?.saveData) return false;
  return c?.type ? ['wifi', 'ethernet'].includes(c.type) : matchMedia('(pointer: fine)').matches;
}

export function relay_viewer_open(id) {
  const d = document.getElementById(id);
  if (!d || d.open) return;
  back.set(id, document.activeElement);
  d.show();
  const w = Math.min(innerWidth * 0.6, 60 * rem()), h = innerHeight * 0.86;
  place(d, innerWidth - w - rem(), (innerHeight - h) / 2, w, h);
  d.querySelector('.slides')?.focus({ preventScroll: true });

  d.addEventListener('pointermove', (e) => { const s = edges(d, e); d.style.cursor = s ? `${s}-resize` : ''; });
  d.addEventListener('pointerdown', (e) => {
    const side = edges(d, e);
    const move = !side && !small() && !('full' in d.dataset) && e.target.closest?.('.viewer > header') && !e.target.closest('button');
    if (e.button !== 0 || !(side || move)) return;
    e.preventDefault();
    const [x, y, w, h] = box(d);
    d.setPointerCapture(e.pointerId);
    const drag = (m) => {
      const dx = m.clientX - e.clientX, dy = m.clientY - e.clientY;
      if (move) { place(d, x + dx, y + dy, w, h); return; }
      const west = side.includes('w'), north = side.startsWith('n');
      // The opposite edge stays where it is, also at the smallest size.
      const nw = Math.max(18 * rem(), west ? Math.min(w - dx, x + w) : side.includes('e') ? Math.min(w + dx, innerWidth - x) : w);
      const nh = Math.max(14 * rem(), north ? Math.min(h - dy, y + h) : side.startsWith('s') ? Math.min(h + dy, innerHeight - y) : h);
      place(d, west ? x + w - nw : x, north ? y + h - nh : y, nw, nh);
    };
    const end = () => { d.removeEventListener('pointermove', drag); d.removeEventListener('lostpointercapture', end); };
    d.addEventListener('pointermove', drag);
    d.addEventListener('lostpointercapture', end);
  });
  d.addEventListener('keydown', (e) => {
    const button = { Escape: 'close', ArrowLeft: 'prev', ArrowRight: 'next' }[e.key];
    // In a video the arrow keys belong to the player.
    if (!button || (button !== 'close' && e.target.closest('video'))) return;
    e.preventDefault();
    e.stopPropagation();
    d.querySelector(`[data-do="${button}"]`)?.click();
  });
  const s = d.querySelector('.slides');
  // A video that is no longer in view would go on talking.
  s?.addEventListener('scroll', () => {
    const { top, bottom } = s.getBoundingClientRect();
    for (const v of s.querySelectorAll('video')) { const r = v.getBoundingClientRect(); if (r.bottom <= top + 1 || r.top >= bottom - 1) v.pause(); }
  });
  const fit = () => { if (d.isConnected) place(d, ...box(d)); else removeEventListener('resize', fit); };
  addEventListener('resize', fit);
}
/** Everything dragging can do is also a button: larger, smaller, the other side of the screen. */
export function relay_viewer_do(id, what) {
  const d = document.getElementById(id);
  if (!d) return;
  const [x, y, w, h] = box(d);
  if (what === 'side') { place(d, x + w / 2 > innerWidth / 2 ? rem() : innerWidth - w - rem(), y, w, h); return; }
  const f = what === 'larger' ? 1.2 : 1 / 1.2;
  place(d, x - (w * f - w) / 2, y - (h * f - h) / 2, w * f, h * f);
}
/** Every slide is as high as the visible part. */
export function relay_viewer_go(id, index) {
  const s = document.querySelector(`#${CSS.escape(id)} .slides`);
  if (s) s.scrollTop = index * s.clientHeight;
}
/** Gives the focus back, unless the person has moved on to something else. */
export function relay_viewer_closed(id) {
  const e = back.get(id);
  back.delete(id);
  setTimeout(() => { if ((document.activeElement ?? document.body) === document.body && e?.isConnected) e.focus({ preventScroll: true }); }, 0);
}

// ---- PDF pages, in browsers only: the apps do this without a page.

let policy;
let count = 0;
const files = new Map();
function ask(id, message, move = []) {
  const f = files.get(id);
  if (!f) return Promise.reject(new Error('closed'));
  const n = ++count;
  return new Promise((ok, no) => {
    // A file can be made to need forever. Then its worker ends, and nothing else notices.
    const t = setTimeout(() => { relay_pdf_close(id); no(new Error('slow')); }, 30_000);
    f.open.set(n, (d) => { clearTimeout(t); f.open.delete(n); if ('error' in d) no(new Error(d.error)); else ok(d.answer); });
    f.worker.postMessage({ n, ...message }, move);
  });
}
/** Takes the bytes away. The answer: a number for the file, then the shape of every page. */
export async function relay_pdf_open(bytes) {
  const url = '/pdf/worker.js';
  policy ??= globalThis.trustedTypes?.createPolicy('relay-pdf', { createScriptURL: () => url }) ?? { createScriptURL: () => url };
  const worker = new Worker(policy.createScriptURL(url), { type: 'module' });
  const id = ++count;
  const open = new Map();
  files.set(id, { worker, open });
  worker.onmessage = ({ data }) => open.get(data.n)?.(data);
  worker.onerror = (e) => { e.preventDefault(); for (const f of [...open.values()]) f({ error: 'crashed' }); relay_pdf_close(id); };
  try {
    return Float64Array.of(id, ...await ask(id, { op: 'open', bytes }, [bytes.buffer]));
  } catch (e) {
    relay_pdf_close(id);
    throw e;
  }
}
export async function relay_pdf_page(id, page, width) {
  return URL.createObjectURL(new Blob([await ask(id, { op: 'page', page, width })], { type: 'image/png' }));
}
export function relay_pdf_text(id, page) { return ask(id, { op: 'text', page }); }
export function relay_pdf_close(id) { files.get(id)?.worker.terminate(); files.delete(id); }
