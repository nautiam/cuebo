import type { Cue, ProjectDocument, Track } from "../backend/port";
import { resolveFollowers } from "../document/followers";
import { wrapFrame } from "../timecode/timecode";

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

/**
 * Every cue on `track`, followers resolved, by position then cue type order, with their console
 * numbers. Numbered from all of them, so a cue keeps its number whichever cues are exported.
 */
export function trackConsoleCues(doc: ProjectDocument, track: Track) {
  const typeOrder = new Map(doc.cueTypes.map((type, index) => [type.id, index]));
  const cues = resolveFollowers(doc, doc)
    .cues.filter((cue) => cue.trackId === track.id)
    .map((cue) => ({ cue, position: wrapFrame(cue.frame + track.offsetFrames, track.frameRate) }))
    .sort(
      (a, b) =>
        a.position - b.position ||
        (typeOrder.get(a.cue.typeId) ?? 0) - (typeOrder.get(b.cue.typeId) ?? 0),
    );
  return { cues, numbers: consoleCueNumbers(cues.map(({ cue }) => cue)) };
}

// Allowed, since cues of different types may share a number, but both fire the one console cue.
export function duplicateNumbers(trackName: string, numbers: readonly string[]): string[] {
  const uses = new Map<string, number>();
  for (const number of numbers) uses.set(number, (uses.get(number) ?? 0) + 1);
  return [...uses]
    .filter(([, count]) => count > 1)
    .map(([number]) => `duplicate-number:${trackName}:${number}`);
}
