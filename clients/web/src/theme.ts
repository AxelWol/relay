export type Theme = 'auto' | 'light' | 'dark';
export const theme = (): Theme => { try { const v = localStorage.getItem('theme'); return v === 'light' || v === 'dark' ? v : 'auto'; } catch { return 'auto'; } };
export function applyTheme(v: Theme) {
  try { localStorage.setItem('theme', v); } catch { /* private window */ }
  document.documentElement.dataset['theme'] = v;
}
