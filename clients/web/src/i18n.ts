import de from '../../../locales/de.json' with { type: 'json' };
import en from '../../../locales/en.json' with { type: 'json' };

export type Lang = 'de' | 'en';
export type Key = keyof typeof en;
const all: Record<Lang, Record<string, string>> = { de, en };

const stored = () => { try { return localStorage.getItem('lang'); } catch { return null; } };
const pick = (): Lang => {
  const s = stored() ?? navigator.language;
  return s.startsWith('de') ? 'de' : 'en';
};
let lang: Lang = pick();

export const language = () => lang;
export function setLanguage(l: Lang) {
  lang = l;
  try { localStorage.setItem('lang', l); } catch { /* private window */ }
  document.documentElement.lang = l;
}

/** Looks up a text. Texts with `n` have a singular and a plural form. */
export function t(key: string, vars: Record<string, string | number> = {}): string {
  const n = vars['n'];
  const form = typeof n === 'number' ? `${key}_${n === 1 ? 'one' : 'other'}` : key;
  const text = all[lang][form] ?? all[lang][key] ?? key;
  return text.replace(/\{(\w+)\}/g, (_, v: string) => String(vars[v] ?? ''));
}
export function errorText(e: unknown): string {
  const { code = 'unknown', message = '' } = (e ?? {}) as { code?: string; message?: string };
  const known = `error.${code === 'insecure_server' ? 'insecure' : code}`;
  return t(known in all.en ? known : 'error.unknown', { message });
}

/** British people do not want American times: use the regional form of the browser if it fits. */
const region = () => navigator.languages.find((l) => l.startsWith(lang)) ?? lang;
export const time = (d: string) => new Intl.DateTimeFormat(region(), { hour: '2-digit', minute: '2-digit' }).format(new Date(d));
export const dateTime = (d: string) => new Intl.DateTimeFormat(region(), { dateStyle: 'medium', timeStyle: 'short' }).format(new Date(d));
export function day(d: string, now = new Date()): string {
  const x = new Date(d);
  const midnight = (v: Date) => new Date(v.getFullYear(), v.getMonth(), v.getDate()).getTime();
  const ago = Math.round((midnight(now) - midnight(x)) / 86_400_000);
  if (ago === 0) return t('chat.today');
  if (ago === 1) return t('chat.yesterday');
  return new Intl.DateTimeFormat(region(), { dateStyle: 'full' }).format(x);
}
export function size(bytes: number): string {
  const [v, unit] = bytes < 1000 ? [bytes, 'byte'] : bytes < 1e6 ? [bytes / 1e3, 'kilobyte'] : bytes < 1e9 ? [bytes / 1e6, 'megabyte'] : [bytes / 1e9, 'gigabyte'];
  return new Intl.NumberFormat(region(), { style: 'unit', unit, maximumFractionDigits: v < 10 && unit !== 'byte' ? 1 : 0 }).format(v);
}
