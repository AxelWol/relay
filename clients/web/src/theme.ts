import type { ServerInfo } from './types';

export type Theme = 'auto' | 'light' | 'dark';
export const theme = (): Theme => { try { const v = localStorage.getItem('theme'); return v === 'light' || v === 'dark' ? v : 'auto'; } catch { return 'auto'; } };
export function applyTheme(v: Theme) {
  try { localStorage.setItem('theme', v); } catch { /* private window */ }
  document.documentElement.dataset['theme'] = v;
}

type Look = Pick<ServerInfo, 'display_name' | 'colors' | 'logo'>;
/** With its own look, the organisation's name stands where "Relay" would. */
export const title = (s?: Look) => (s && (s.colors || s.logo) ? s.display_name : 'Relay');
export const logo = (s: Look) => (s.logo ? `/v1/logo/${s.logo}` : '/icon.svg');
/** Colour and icon of the organisation. The server made the colours readable. */
export function applyBrand(s: Look) {
  const root = document.documentElement.style;
  const ok = (c: string) => /^#[0-9a-f]{6}$/.test(c);
  if (s.colors && ok(s.colors.light) && ok(s.colors.dark)) root.setProperty('--petrol', `light-dark(${s.colors.light}, ${s.colors.dark})`);
  else root.removeProperty('--petrol');
  const icon = document.querySelector('link[rel="icon"]');
  if (icon && icon.getAttribute('href') !== logo(s)) { icon.setAttribute('href', logo(s)); icon.toggleAttribute('type', false); }
}
