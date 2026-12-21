import type { Cue } from "../backend/port";

export type PlacedCue = Pick<Cue, "id" | "trackId" | "number">;

// Eos and grandMA3 both take a cue number with up to three decimals.
const PLAIN = /^\d+(\.\d{1,3})?$/;

/**
 * The number each cue goes to a console with, by cue id: its own when plain, else the next whole
 * number after the largest plain one on its track. `cues` come in time order.
 */
export function consoleCueNumbers(cues: readonly PlacedCue[]): Map<string, string> {
  const plain = (cue: PlacedCue) =>
    cue.number !== null && PLAIN.test(cue.number) ? cue.number : null;
  const next = new Map<string, number>();
  for (const cue of cues) {
    const most = Math.floor(Number(plain(cue) ?? 0)) + 1;
    next.set(cue.trackId, Math.max(next.get(cue.trackId) ?? 1, most));
  }
  const numbers = new Map<string, string>();
  for (const cue of cues) {
    const own = plain(cue);
    if (own !== null) {
      numbers.set(cue.id, own);
      continue;
    }
    const number = next.get(cue.trackId) ?? 1;
    next.set(cue.trackId, number + 1);
    numbers.set(cue.id, String(number));
  }
  return numbers;
}
