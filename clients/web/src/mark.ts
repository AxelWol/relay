/** Which messages of the open conversation are marked as new: those after `from`, up to `to`. */
export type Mark = { id: string; from: number; to?: number; read?: number };

/**
 * The mark after a look at the newest message, `last`. `caught`: the reader is at the end and the window is visible.
 * What arrives before their eyes is not new to them. What arrives while they are away or read further up is.
 */
export function look(m: Mark, last: number, caught: boolean): Mark {
  if (caught) return m.to !== undefined && m.read === last ? m : { ...m, to: m.to ?? last, read: last };
  return m.to !== undefined && last > (m.read ?? last) ? { id: m.id, from: m.read ?? last } : m;
}
