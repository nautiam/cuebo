export interface History<T> {
  past: T[];
  present: T;
  future: T[];
  /** The state last written to disk, compared by identity. */
  savedPresent: T | null;
}

export const HISTORY_LIMIT = 200;

export function createHistory<T>(initial: T, saved: boolean): History<T> {
  return { past: [], present: initial, future: [], savedPresent: saved ? initial : null };
}

export function apply<T>(h: History<T>, next: T): History<T> {
  if (next === h.present) return h;
  const past = [...h.past, h.present].slice(-HISTORY_LIMIT);
  return { ...h, past, present: next, future: [] };
}

export function undo<T>(h: History<T>): History<T> {
  const previous = h.past.at(-1);
  if (previous === undefined) return h;
  return { ...h, past: h.past.slice(0, -1), present: previous, future: [h.present, ...h.future] };
}

export function redo<T>(h: History<T>): History<T> {
  const [next, ...future] = h.future;
  if (next === undefined) return h;
  return { ...h, past: [...h.past, h.present], present: next, future };
}

export function markSaved<T>(h: History<T>): History<T> {
  return { ...h, savedPresent: h.present };
}

export function isDirty<T>(h: History<T>): boolean {
  return h.present !== h.savedPresent;
}
