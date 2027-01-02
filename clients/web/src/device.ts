// Settings of this device alone. They are not sent anywhere.
const read = (k: string) => { try { return localStorage.getItem(k); } catch { return null; } };
const write = (k: string, v: string | null) => { try { if (v === null) localStorage.removeItem(k); else localStorage.setItem(k, v); } catch { /* private window */ } };

/** What is kept to recognise the code of the app lock, or nothing. */
export const lock = () => read('lock');
/** The app asks for the code again after a break of so many minutes. */
export const BREAKS = [1, 5, 15, 60];
export const lockAfter = () => Number(read('lock_after') ?? 5);
export const setLockAfter = (minutes: number) => write('lock_after', String(minutes));
export function setLock(kept: string | null) {
  write('lock', kept);
  setTries(0, 0);
}
/** Wrong codes in a row, and when the next one may be entered. A reload does not reset them. */
export const tries = () => ({ wrong: Number(read('lock_wrong') ?? 0), until: Number(read('lock_until') ?? 0) });
export function setTries(wrong: number, until: number) {
  write('lock_wrong', wrong ? String(wrong) : null);
  write('lock_until', until ? String(until) : null);
}
export const covers = () => read('cover') === '1';
export const setCovers = (on: boolean) => write('cover', on ? '1' : null);
