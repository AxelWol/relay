// The menu at each conversation in the list: its place, its keys and the focus. Both clients use
// this file. The menu hears `cancel` when it should close.

let end;
/** Where the focus goes afterwards: the button, or what took its place in the list. */
let from;
const buttons = () => [...document.querySelectorAll('.lists .toggle')];
const items = (m) => [...m.querySelectorAll('[role^="menuitem"]')];
const lost = () => !document.activeElement || document.activeElement === document.body;

function place(m, b) {
  const r = b.getBoundingClientRect(), gap = 8;
  // Set through the object model: style attributes are forbidden by the policy of the page.
  const w = m.offsetWidth, h = m.offsetHeight;
  // Beside the button, where it hides nothing of the list. On a phone below or above it.
  const beside = r.right + w + gap <= innerWidth;
  const below = r.bottom + h + gap <= innerHeight || r.top < h + gap;
  const x = beside ? r.right : Math.min(r.left, innerWidth - w - gap);
  const y = beside ? r.top : below ? r.bottom : r.top - h;
  m.style.left = `${Math.max(gap, x)}px`;
  m.style.top = `${Math.max(gap, Math.min(y, innerHeight - h - gap))}px`;
}

export function relay_menu_open(id, button) {
  const m = document.getElementById(id), b = document.getElementById(button);
  if (!m || !b) return;
  end?.();
  from = { b, of: b.dataset.of, at: buttons().indexOf(b) };
  // Above everything, and not cut off by the list that scrolls.
  m.showPopover?.();
  place(m, b);
  const close = () => m.dispatchEvent(new Event('cancel'));
  // The button closes its menu itself.
  const outside = (e) => { if (!m.contains(e.target) && !b.contains(e.target)) close(); };
  const keys = (e) => {
    const all = items(m), at = all.indexOf(document.activeElement), last = all.length - 1;
    const to = { ArrowDown: at < last ? at + 1 : 0, ArrowUp: at > 0 ? at - 1 : last, Home: 0, End: last }[e.key];
    if (to !== undefined) all[to]?.focus();
    else if (e.key === 'ArrowRight' && all[at]?.ariaHasPopup) all[at].click();
    else if (e.key === 'ArrowLeft') m.querySelector('[data-back]')?.click();
    else if (e.key === 'Escape') close();
    else {
      // Goes on from the button.
      if (e.key === 'Tab') { b.focus(); close(); }
      return;
    }
    e.preventDefault();
    e.stopPropagation();
  };
  const list = b.closest('.lists');
  m.addEventListener('keydown', keys);
  document.addEventListener('pointerdown', outside, true);
  addEventListener('resize', close);
  list?.addEventListener('scroll', close);
  end = () => {
    end = undefined;
    m.removeEventListener('keydown', keys);
    document.removeEventListener('pointerdown', outside, true);
    removeEventListener('resize', close);
    list?.removeEventListener('scroll', close);
    if ((lost() || m.contains(document.activeElement)) && b.isConnected) b.focus({ preventScroll: true });
  };
  items(m)[0]?.focus({ preventScroll: true });
}
/** The menu shows other entries now. */
export function relay_menu_page(id) {
  const m = document.getElementById(id);
  if (!m) return;
  if (from?.b.isConnected) place(m, from.b);
  (m.querySelector('[aria-checked="true"]') ?? items(m)[0])?.focus({ preventScroll: true });
}
export function relay_menu_closed() { end?.(); }
/** After an action the conversation may stand elsewhere in the list, or not at all. */
export function relay_menu_back() {
  setTimeout(() => {
    if (!from || !lost()) return;
    const all = buttons();
    (from.b.isConnected ? from.b : all.find((x) => x.dataset.of === from.of) ?? all[Math.min(from.at, all.length - 1)])?.focus();
  }, 60);
}
