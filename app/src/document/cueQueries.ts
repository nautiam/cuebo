import { exactFps } from "../timecode/timecode";
import { parseCueNumber } from "./cueText";
import type { Cue, CueType, FrameRate, ProjectDocument } from "./model";

// The only place that reads whether a type is hidden (hiddenReads.test.ts keeps it so).
function hides(doc: ProjectDocument, trackId: string | null): (type: CueType) => boolean {
  if (doc.cueTypeVisibility === "project") return (type) => type.hidden;
  const track = doc.tracks.find((candidate) => candidate.id === trackId);
  if (!track) return () => false;
  const hidden = new Set(track.hiddenCueTypes);
  return (type) => hidden.has(type.id);
}

/** Per track with no track (or one not there), every type shows. */
export function isShown(doc: ProjectDocument, trackId: string | null, typeId: string): boolean {
  const type = doc.cueTypes.find((candidate) => candidate.id === typeId);
  return type !== undefined && !hides(doc, trackId)(type);
}

export function shownTypes(doc: ProjectDocument, trackId: string | null): CueType[] {
  const hidden = hides(doc, trackId);
  return doc.cueTypes.filter((type) => !hidden(type));
}

/** In the order of `cueTypes`. */
export function hiddenTypeIds(doc: ProjectDocument, trackId: string | null): string[] {
  const hidden = hides(doc, trackId);
  return doc.cueTypes.filter(hidden).map((type) => type.id);
}

export function shownOnAny(
  doc: ProjectDocument,
  trackIds: readonly string[],
  typeId: string,
): boolean {
  return trackIds.some((trackId) => isShown(doc, trackId, typeId));
}

/** The types the keys 1 to 9 and 0 drop a cue on. */
export function dropSlots(doc: ProjectDocument, trackId: string | null): CueType[] {
  return shownTypes(doc, trackId).slice(0, 10);
}

interface Listed {
  cueTypes: ProjectDocument["cueTypes"];
  tracks: ProjectDocument["tracks"];
  visibility: ProjectDocument["cueTypeVisibility"];
  cues: readonly Cue[];
}

// The clock and the countdown ask every frame, and a dozen readers after every edit: each list
// is worked out once per version of the cues. Only the latest cues are kept, so undo history
// holds no lists.
let listedFor: readonly Cue[] | null = null;
let listed = new Map<string, Listed>();

/** The cues a person sees for a track: time order, then cue type order, then file order. */
export function trackCues(
  doc: ProjectDocument,
  trackId: string | null,
  solo: readonly string[] | null,
): readonly Cue[] {
  if (trackId === null) return [];
  if (listedFor !== doc.cues) {
    listedFor = doc.cues;
    listed = new Map();
  }
  const key = `${trackId}\n${solo === null ? "*" : solo.join("\n")}`;
  const known = listed.get(key);
  if (
    known &&
    known.cueTypes === doc.cueTypes &&
    known.tracks === doc.tracks &&
    known.visibility === doc.cueTypeVisibility
  ) {
    return known.cues;
  }
  const cues = sortedCues(doc, trackId, solo);
  listed.set(key, {
    cueTypes: doc.cueTypes,
    tracks: doc.tracks,
    visibility: doc.cueTypeVisibility,
    cues,
  });
  return cues;
}

function sortedCues(doc: ProjectDocument, trackId: string, solo: readonly string[] | null) {
  const order = new Map<string, number>();
  shownTypes(doc, trackId).forEach((type, index) => {
    if (solo === null || solo.includes(type.id)) order.set(type.id, index);
  });
  return Object.freeze(
    doc.cues
      .filter((cue) => cue.trackId === trackId && order.has(cue.typeId))
      .sort((a, b) => a.frame - b.frame || (order.get(a.typeId) ?? 0) - (order.get(b.typeId) ?? 0)),
  );
}

// Both expect `cues` in time order, as trackCues returns them.
export function nextCueIndex(cues: readonly Cue[], frame: number): number {
  let low = 0;
  let high = cues.length;
  while (low < high) {
    const middle = (low + high) >> 1;
    if ((cues[middle]?.frame ?? 0) <= frame) low = middle + 1;
    else high = middle;
  }
  return low < cues.length ? low : -1;
}

export function currentCueIndex(cues: readonly Cue[], frame: number): number {
  const next = nextCueIndex(cues, frame);
  return (next < 0 ? cues.length : next) - 1;
}

// Only what the CUE cell takes, so `Number()` never reads "1e1" or "0x10"; a comma may be the point.
export function cueByNumber(cues: readonly Cue[], number: string): Cue | undefined {
  const parsed = parseCueNumber(number.replace(",", "."));
  if (!parsed.ok || parsed.value === null) return undefined;
  const wanted = Number(parsed.value);
  return cues.find((cue) => cue.number !== null && Number(cue.number) === wanted);
}

/** How many frames the fade wedge of a cue covers on the waveform. */
export function fadeFrames(cues: readonly Cue[], cue: Cue, rate: FrameRate): number {
  if (!cue.fadeToNext) return fadeFramesBefore(cue, rate, undefined);
  const next = cues.find((other) => other.typeId === cue.typeId && other.frame > cue.frame);
  return fadeFramesBefore(cue, rate, next?.frame);
}

/** fadeFrames when the frame of the next later cue of the same type is already known. */
export function fadeFramesBefore(cue: Cue, rate: FrameRate, nextFrame: number | undefined): number {
  if (cue.fadeToNext) return nextFrame === undefined ? 0 : nextFrame - cue.frame;
  if (cue.fadeUp === null) return 0;
  const [frames, seconds] = exactFps(rate);
  return Math.floor((cue.fadeUp * frames) / seconds + 1e-9);
}

const pad = (value: number) => String(value).padStart(2, "0");

/** Rounded down: "0.0s" only shows once the cue is less than a tenth away. */
export function formatCountdown(seconds: number): string {
  const time = Math.max(0, seconds);
  if (time < 60) return `${(Math.floor(time * 10 + 1e-9) / 10).toFixed(1)}s`;
  const whole = Math.floor(time);
  const minutes = Math.floor(whole / 60);
  if (minutes < 60) return `${minutes}:${pad(whole % 60)}`;
  return `${Math.floor(minutes / 60)}:${pad(minutes % 60)}:${pad(whole % 60)}`;
}
