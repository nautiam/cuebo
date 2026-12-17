import { type EndOfTrack, fileNameOf, type MediaSlot, MIN_SLOT_GAIN_DB } from "../backend/port";
import {
  exactFps,
  floorDiv,
  frameNumberFromTimecode,
  framesPerDay,
  nominalFps,
  timecodeFromFrameNumber,
} from "../timecode/timecode";
import { TRACK_COLORS } from "./defaults";
import {
  type FrameRate,
  MAX_PRE_ROLL_SECONDS,
  MAX_VIDEO_OFFSET_SECONDS,
  type MediaRef,
  type ProjectDocument,
  type Track,
  type VideoSlot,
} from "./model";

export interface NewTrackInput {
  name?: string;
  mediaPath: string | null;
  frameRate: FrameRate;
  preRollSeconds: number;
}

export interface TrackTiming {
  frameRate: FrameRate;
  /** In frames of `frameRate`. */
  offsetFrames: number;
  preRollSeconds: number;
}

export function trackNameFromPath(fileName: string): string {
  const dot = fileName.lastIndexOf(".");
  return dot > 0 ? fileName.slice(0, dot) : fileName;
}

function mediaRef(path: string | null, keep?: MediaRef | null): MediaRef | null {
  if (path === null) return null;
  // The relative path is worked out when the project is saved, once its folder is known.
  return {
    relativePath: null,
    absolutePath: path,
    offsetSeconds: keep?.offsetSeconds ?? 0,
    hidden: keep?.hidden ?? false,
    gainDb: keep?.gainDb ?? 0,
    muted: keep?.muted ?? false,
  };
}

function updateTrack(
  doc: ProjectDocument,
  id: string,
  change: (track: Track) => Track,
): ProjectDocument {
  if (!doc.tracks.some((track) => track.id === id)) return doc;
  return { ...doc, tracks: doc.tracks.map((track) => (track.id === id ? change(track) : track)) };
}

/** `hidden`: the cue types the new track hides. */
export function addTrack(
  doc: ProjectDocument,
  input: NewTrackInput,
  newId: () => string,
  hidden: readonly string[] = [],
): ProjectDocument {
  const fallback = input.mediaPath
    ? trackNameFromPath(fileNameOf(input.mediaPath))
    : `Track ${doc.tracks.length + 1}`;
  const track: Track = {
    id: newId(),
    name: input.name?.trim() || fallback,
    color: TRACK_COLORS[doc.tracks.length % TRACK_COLORS.length] ?? TRACK_COLORS[0],
    media: { main: mediaRef(input.mediaPath), aux1: null, aux2: null },
    frameRate: input.frameRate,
    offsetFrames: 0,
    preRollSeconds: input.preRollSeconds,
    endOfTrack: null,
    ltcChannels: [],
    hiddenCueTypes: [...hidden],
  };
  return { ...doc, tracks: [...doc.tracks, track] };
}

export function setTrackEndOfTrack(
  doc: ProjectDocument,
  id: string,
  value: EndOfTrack | null,
): ProjectDocument {
  return updateTrack(doc, id, (track) => ({ ...track, endOfTrack: value }));
}

export function duplicateTrack(
  doc: ProjectDocument,
  id: string,
  name: string,
  newId: () => string,
): { doc: ProjectDocument; id: string } {
  const index = doc.tracks.findIndex((track) => track.id === id);
  const original = doc.tracks[index];
  if (!original) return { doc, id };
  const copy: Track = { ...original, id: newId(), name };
  const cues = doc.cues
    .filter((cue) => cue.trackId === id)
    .map((cue) => ({ ...cue, id: newId(), trackId: copy.id }));
  const tracks = [...doc.tracks.slice(0, index + 1), copy, ...doc.tracks.slice(index + 1)];
  return { doc: { ...doc, tracks, cues: [...doc.cues, ...cues] }, id: copy.id };
}

export function renameTrack(doc: ProjectDocument, id: string, name: string): ProjectDocument {
  return updateTrack(doc, id, (track) => ({ ...track, name }));
}

export function setTrackColor(doc: ProjectDocument, id: string, color: string): ProjectDocument {
  return updateTrack(doc, id, (track) => ({ ...track, color }));
}

export function setTrackMedia(
  doc: ProjectDocument,
  id: string,
  mediaPath: string | null,
): ProjectDocument {
  return updateTrack(doc, id, (track) => ({
    ...track,
    media: { ...track.media, main: mediaRef(mediaPath, track.media.main) },
  }));
}

/** A new file keeps the slot's offset, visibility and mix, so relinking a moved video loses none. */
export function setVideoSlot(
  doc: ProjectDocument,
  id: string,
  slot: VideoSlot,
  path: string | null,
): ProjectDocument {
  const track = doc.tracks.find((candidate) => candidate.id === id);
  const old = track?.media[slot] ?? null;
  if (!track || (old?.absolutePath ?? null) === path) return doc;
  return updateTrack(doc, id, (track) => ({
    ...track,
    media: { ...track.media, [slot]: mediaRef(path, old) },
  }));
}

function updateSlot(
  doc: ProjectDocument,
  id: string,
  slot: MediaSlot,
  change: Partial<MediaRef>,
): ProjectDocument {
  const old = doc.tracks.find((track) => track.id === id)?.media[slot];
  if (!old) return doc;
  const next = { ...old, ...change };
  if (
    next.offsetSeconds === old.offsetSeconds &&
    next.hidden === old.hidden &&
    next.gainDb === old.gainDb &&
    next.muted === old.muted
  ) {
    return doc;
  }
  return updateTrack(doc, id, (track) => ({ ...track, media: { ...track.media, [slot]: next } }));
}

export function setVideoOffset(
  doc: ProjectDocument,
  id: string,
  slot: VideoSlot,
  seconds: number,
): ProjectDocument {
  if (!Number.isFinite(seconds)) return doc;
  const offsetSeconds = Math.min(
    MAX_VIDEO_OFFSET_SECONDS,
    Math.max(-MAX_VIDEO_OFFSET_SECONDS, seconds),
  );
  return updateSlot(doc, id, slot, { offsetSeconds });
}

export function setVideoHidden(
  doc: ProjectDocument,
  id: string,
  slot: VideoSlot,
  hidden: boolean,
): ProjectDocument {
  return updateSlot(doc, id, slot, { hidden });
}

/** Clamped to MIN_SLOT_GAIN_DB..0 and put on the slider's half-decibel steps. */
export function slotGain(db: number): number {
  return Math.min(0, Math.max(MIN_SLOT_GAIN_DB, Math.round(db * 2) / 2));
}

export function setSlotGain(
  doc: ProjectDocument,
  id: string,
  slot: MediaSlot,
  db: number,
): ProjectDocument {
  if (!Number.isFinite(db)) return doc;
  return updateSlot(doc, id, slot, { gainDb: slotGain(db) });
}

export function setSlotMuted(
  doc: ProjectDocument,
  id: string,
  slot: VideoSlot,
  muted: boolean,
): ProjectDocument {
  return updateSlot(doc, id, slot, { muted });
}

export function moveTrack(doc: ProjectDocument, id: string, toIndex: number): ProjectDocument {
  const from = doc.tracks.findIndex((track) => track.id === id);
  const to = Math.max(0, Math.min(doc.tracks.length - 1, toIndex));
  const moving = doc.tracks[from];
  if (!moving || from === to) return doc;
  const tracks = doc.tracks.filter((track) => track.id !== id);
  tracks.splice(to, 0, moving);
  return { ...doc, tracks };
}

export function removeTrack(doc: ProjectDocument, id: string): ProjectDocument {
  if (!doc.tracks.some((track) => track.id === id)) return doc;
  return {
    ...doc,
    tracks: doc.tracks.filter((track) => track.id !== id),
    cues: doc.cues.filter((cue) => cue.trackId !== id),
  };
}

/** The offset that shows the same timecode at another frame rate, or the nearest one that exists. */
export function offsetAtRate(offsetFrames: number, from: FrameRate, to: FrameRate): number {
  if (from === to) return offsetFrames;
  const shown = timecodeFromFrameNumber(offsetFrames, from);
  const clamped = { ...shown, frames: Math.min(shown.frames, nominalFps(to) - 1) };
  const direct = frameNumberFromTimecode(clamped, to);
  if (direct.ok) return direct.value;
  // Only drop-frame can refuse a clamped timecode: frames 00 and 01 of a dropped minute.
  const next = frameNumberFromTimecode({ ...clamped, frames: 2 }, to);
  return next.ok ? next.value : 0;
}

/** The frame at the same moment of the music at another frame rate, rounded down. */
export function frameAtRate(frame: number, from: FrameRate, to: FrameRate): number {
  const [fromFrames, fromSeconds] = exactFps(from);
  const [toFrames, toSeconds] = exactFps(to);
  return floorDiv(frame * toFrames * fromSeconds, toSeconds * fromFrames);
}

export function setTrackTiming(
  doc: ProjectDocument,
  id: string,
  timing: TrackTiming,
): ProjectDocument {
  const { frameRate, offsetFrames, preRollSeconds } = timing;
  if (
    !Number.isInteger(offsetFrames) ||
    offsetFrames < 0 ||
    offsetFrames >= framesPerDay(frameRate)
  ) {
    throw new RangeError("offset must be a timecode within 24 hours");
  }
  if (!(preRollSeconds >= 0 && preRollSeconds <= MAX_PRE_ROLL_SECONDS)) {
    throw new RangeError("pre-roll must be between 0 and 3600 seconds");
  }
  const current = doc.tracks.find((track) => track.id === id);
  if (!current) return doc;
  const retimed = updateTrack(doc, id, (track) => ({
    ...track,
    frameRate,
    offsetFrames,
    preRollSeconds,
  }));
  if (current.frameRate === frameRate) return retimed;
  // Cues stay at the same moment of the music, so their frame numbers follow the new rate.
  return {
    ...retimed,
    cues: doc.cues.map((cue) =>
      cue.trackId === id
        ? { ...cue, frame: frameAtRate(cue.frame, current.frameRate, frameRate) }
        : cue,
    ),
  };
}

export function setTrackLtcChannels(
  doc: ProjectDocument,
  id: string,
  channels: readonly number[],
): ProjectDocument {
  const wanted = [...new Set(channels)].sort((a, b) => a - b);
  const current = doc.tracks.find((track) => track.id === id);
  if (!current || current.ltcChannels.join() === wanted.join()) return doc;
  return updateTrack(doc, id, (track) => ({ ...track, ltcChannels: wanted }));
}

export interface LtcApply {
  trackId: string;
  /** Left as it is when not given: a rate Cuebo does not offer is never set. */
  rate?: FrameRate;
  offsetFrames?: number;
  ltcChannels: readonly number[];
}

/** Rate, offset and the channels set aside, together; a new rate moves the cues as TrackDialog does. */
export function applyLtcFromFiles(
  doc: ProjectDocument,
  specs: readonly LtcApply[],
): ProjectDocument {
  return specs.reduce((next, spec) => {
    const track = next.tracks.find((one) => one.id === spec.trackId);
    if (!track) return next;
    let timed = next;
    if (spec.rate !== undefined || spec.offsetFrames !== undefined) {
      timed = setTrackTiming(next, spec.trackId, {
        frameRate: spec.rate ?? track.frameRate,
        offsetFrames: spec.offsetFrames ?? track.offsetFrames,
        preRollSeconds: track.preRollSeconds,
      });
    }
    return setTrackLtcChannels(timed, spec.trackId, spec.ltcChannels);
  }, doc);
}
