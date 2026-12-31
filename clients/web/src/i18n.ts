import en from '../../../locales/en.json' with { type: 'json' };

/** All languages with their own name. Each has a file in `locales/` and one in `locales/emoji/`. */
export const LANGUAGES = {
  da: 'Dansk', de: 'Deutsch', en: 'English', es: 'Español', fr: 'Français', it: 'Italiano', nl: 'Nederlands', pl: 'Polski', pt: 'Português',
} as const;
export type Lang = keyof typeof LANGUAGES;
export type Key = keyof typeof en;
type Texts = Record<string, string>;
export const isLang = (l: string | null | undefined): l is Lang => !!l && Object.hasOwn(LANGUAGES, l);

const stored = () => { try { return localStorage.getItem('lang'); } catch { return null; } };
/** The language chosen before, or the first of the browser's languages that Relay knows. */
export const choose = (wanted: readonly (string | null)[] = [stored(), ...navigator.languages]): Lang => wanted.map((l) => l?.slice(0, 2)).find(isLang) ?? 'en';

let lang: Lang = 'en';
let texts: Texts = en;
/** European Portuguese: its dates and its singular differ from those of Brazil. */
const tag = () => (lang === 'pt' ? 'pt-PT' : lang);
let plural = new Intl.PluralRules('en');

export const language = () => lang;
/** Loads the texts of a language, unless a later choice overtakes it. Offline, the old one stays. */
export async function setLanguage(l: Lang) {
  latest = l;
  const next: Texts = l === 'en' ? en : (await import(`../../../locales/${l}.json`) as { default: Texts }).default;
  if (latest !== l) return;
  [lang, texts] = [l, next];
  plural = new Intl.PluralRules(tag());
  try { localStorage.setItem('lang', l); } catch { /* private window */ }
  document.documentElement.lang = tag();
}
let latest: Lang = lang;

/** Looks up a text. Texts with `n` have a singular and a plural form, and in Polish one more. */
export function t(key: string, vars: Record<string, string | number> = {}): string {
  const n = vars['n'];
  const text = (typeof n === 'number' ? texts[`${key}_${plural.select(n)}`] ?? texts[`${key}_other`] : undefined) ?? texts[key] ?? key;
  return text.replace(/\{(\w+)\}/g, (_, v: string) => String(vars[v] ?? ''));
}
export function errorText(e: unknown): string {
  const { code = 'unknown', message = '' } = (e ?? {}) as { code?: string; message?: string };
  const known = `error.${code === 'insecure_server' ? 'insecure' : code}`;
  return t(known in en ? known : 'error.unknown', { message });
}

/** British people do not want American times: use the regional form of the browser if it fits. */
const region = () => navigator.languages.find((l) => l.startsWith(`${lang}-`)) ?? tag();
export const time = (d: string) => new Intl.DateTimeFormat(region(), { hour: '2-digit', minute: '2-digit' }).format(new Date(d));
export const dateTime = (d: string) => new Intl.DateTimeFormat(region(), { dateStyle: 'medium', timeStyle: 'short' }).format(new Date(d));
/** The time alone is enough for today. */
export const when = (d: string) => (new Date(d).toDateString() === new Date().toDateString() ? time(d) : dateTime(d));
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
