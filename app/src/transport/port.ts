import type { EndOfTrack, EngineAux, FrameRate, TransportDriver } from "../backend/port";

/** How many next-track promises are kept: the engine may move on before it hears of a newer one. */
export const MAX_PROMISED_TRACKS = 4;

export interface TransportState {
  /** Starting: play was asked for and the engine is still preparing the track. */
  status: "stopped" | "starting" | "playing" | "paused";
  trackId: string | null;
  /** Relative to the start of the audio; negative in the pre-roll. */
  positionSamples: number;
  sampleRate: number;
  /** Starting, but the engine could not: it waits for the changed file to be read again. */
  refused?: boolean;
  engine: "none" | "mock" | "audio";
  /** "chase" while the engine moves the playhead by the incoming timecode. */
  driver: TransportDriver;
  /**
   * While playing, when `positionSamples` reaches the ear, in ms since the Unix epoch; null
   * when the engine has not said. Absent from a transport without an engine.
   */
  heardAtMs?: number | null;
}

export interface LoadedTrack {
  id: string;
  sampleRate: number;
  frames: number;
  preRollSamples: number;
  /** The main file's absolute path once its audio was read; null otherwise. */
  mediaPath: string | null;
  frameRate: FrameRate;
  offsetFrames: number;
  ltcChannels: number[];
  /** The mix as it was when the track was read; later changes go by `setSlotMix`. */
  mainGainDb: number;
  aux: [EngineAux | null, EngineAux | null];
}

/** The same track and music with a new timecode, which the engine retimes where it plays. */
export function retimes(a: LoadedTrack | null, b: LoadedTrack | null): boolean {
  return (
    !!a &&
    !!b &&
    (a.frameRate !== b.frameRate || a.offsetFrames !== b.offsetFrames) &&
    a.frames === b.frames &&
    sameButLength(a, b)
  );
}

/** Another length, its file changed: the engine takes it where the track plays. */
export function newLength(a: LoadedTrack | null, b: LoadedTrack | null): boolean {
  return !!a && !!b && a.frames !== b.frames && sameButLength(a, b);
}

function sameButLength(a: LoadedTrack, b: LoadedTrack): boolean {
  return (
    a.id === b.id &&
    a.mediaPath === b.mediaPath &&
    a.ltcChannels.join() === b.ltcChannels.join() &&
    a.sampleRate === b.sampleRate &&
    a.preRollSamples === b.preRollSamples &&
    a.aux.every((aux, slot) => aux?.path === b.aux[slot]?.path)
  );
}

export interface Resume {
  positionSamples: number;
  play: boolean;
}

export interface NextPromise {
  next: LoadedTrack | null;
  endAction: EndOfTrack;
}

/** The playhead. The UI only talks to this; the audio engine will be one implementation. */
export interface Transport {
  getState(): TransportState;
  subscribe(listener: (state: TransportState) => void): () => void;
  /**
   * Puts the playhead at the start of the pre-roll, stopped; the same music with another
   * timecode keeps it where it is. `next` comes with it so the engine keeps the next track's
   * cache from the start of the load. `resume` is where the loaded track goes on when it loads
   * again with other music. `again` has the engine look at the files of the loaded track, and read
   * those that changed; only for a track that does not play.
   */
  load(track: LoadedTrack | null, next?: NextPromise, resume?: Resume, again?: boolean): void;
  play(): void;
  pause(): void;
  /** Clamped to the pre-roll start and the end of the audio. */
  seek(positionSamples: number): void;
  /** When on, a stop puts the playhead back where playback began. */
  setReturnToStart(enabled: boolean): void;
  /**
   * What to do when the loaded track ends: stop, or move on to `next`. A load forgets it unless it
   * carries one. When the transport moves on by itself, its state's trackId becomes `next.id`.
   */
  setNext(next: LoadedTrack | null, endAction: EndOfTrack): void;
  /** Back to Follow. Play, pause and seek do only this while the driver is "chase". */
  stopChasing(): void;
}
