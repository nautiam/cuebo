import { create } from "zustand";
import type { AudioPort, FrameRate, LoopRange } from "../backend/port";
import { useDocument } from "../document/store";
import { onMediaChange, trackLength } from "../project/mediaCache";
import { useSession } from "../project/session";
import { editsLocked, useShowMode } from "../show/showMode";
import { exactFps } from "../timecode/timecode";
import type { Transport } from "./port";

/** A track's loop, in seconds of its audio; null where the point was not set. */
export interface TrackLoop {
  a: number | null;
  b: number | null;
  on: boolean;
}

interface LoopState {
  // For this session only: never in the document, so never in undo or the file.
  byTrack: Record<string, TrackLoop>;
  /** The loop the engine says it plays, after its own clamping. */
  heard: LoopRange | null;
  /** The engine follows incoming timecode: no loop then. */
  chasing: boolean;
  /** An engine says what it plays; without one the page's own loop is all there is. */
  engine: boolean;
}

const NO_LOOP: TrackLoop = { a: null, b: null, on: false };

export const useLoops = create<LoopState>(() => ({
  byTrack: {},
  heard: null,
  chasing: false,
  engine: false,
}));

/** Whether the track's loop plays: asked for, and heard from the engine when there is one. */
export function loopPlays(state: LoopState, trackId: string): boolean {
  return (
    (state.byTrack[trackId]?.on ?? false) && (!state.engine || state.heard?.trackId === trackId)
  );
}

// No audio device runs slower than this; the page does not know the device's rate.
const LOWEST_DEVICE_RATE = 8000;

// A refused loop is asked again after this, not on every tick of the transport.
const RETRY_MS = 1000;

export function loopFor(trackId: string | null): TrackLoop {
  return (trackId && useLoops.getState().byTrack[trackId]) || NO_LOOP;
}

function put(trackId: string, loop: TrackLoop): void {
  useLoops.setState((state) => ({ byTrack: { ...state.byTrack, [trackId]: loop } }));
}

const ordered = (a: number | null, b: number | null) =>
  a !== null && b !== null && b < a ? { a: b, b: a } : { a, b };

export function setLoopPoint(trackId: string, which: "a" | "b", seconds: number): void {
  const loop = loopFor(trackId);
  const points = which === "a" ? ordered(seconds, loop.b) : ordered(loop.a, seconds);
  put(trackId, { ...loop, ...points });
}

export function setLoopRange(trackId: string, a: number, b: number): void {
  put(trackId, { ...ordered(a, b), on: true });
}

export function setLoopOn(trackId: string, on: boolean): void {
  put(trackId, { ...loopFor(trackId), on });
}

export function stopAllLoops(): void {
  const { byTrack } = useLoops.getState();
  if (!Object.values(byTrack).some((loop) => loop.on)) return;
  useLoops.setState({
    byTrack: Object.fromEntries(
      Object.entries(byTrack).map(([id, loop]) => [id, { ...loop, on: false }]),
    ),
  });
}

/** Show Mode and a chase leave the loop alone: its keys, button, edges and OSC do nothing. */
export function loopsLocked(): boolean {
  return editsLocked() || useLoops.getState().chasing;
}

export interface LoopTrack {
  sampleRate: number;
  frames: number;
  frameRate: FrameRate;
}

/**
 * The span the engine is asked to play, in seconds: A defaults to the start and B to the end,
 * both kept inside the track, and never shorter than one frame. Null when that cannot be.
 */
export function fitLoop(loop: TrackLoop, track: LoopTrack): { start: number; end: number } | null {
  const { sampleRate: rate, frames: end } = track;
  if (!(rate > 0) || end <= 0) return null;
  const inside = (sample: number) => Math.min(Math.max(sample, 0), end);
  let a = inside(Math.round((loop.a ?? 0) * rate));
  let b = inside(loop.b === null ? end : Math.round(loop.b * rate));
  if (b < a) [a, b] = [b, a];
  const [num, den] = exactFps(track.frameRate);
  // The engine refuses less than a frame at its own rate, after rounding each end up to it:
  // one sample of the slowest device spare keeps that frame whole on any device.
  const shortest = Math.ceil((rate * den) / num) + Math.ceil(rate / LOWEST_DEVICE_RATE);
  if (b - a < shortest) {
    b = Math.min(a + shortest, end);
    a = Math.max(0, b - shortest);
  }
  if (b - a < shortest) return null;
  return { start: a / rate, end: b / rate };
}

function wanted(trackId: string): LoopRange | null {
  const loop = loopFor(trackId);
  if (!loop.on) return null;
  const track = useDocument.getState().document.tracks.find((one) => one.id === trackId);
  const length = trackLength(trackId);
  if (!track || !length) return null;
  const fitted = fitLoop(loop, { ...length, frameRate: track.frameRate });
  return fitted && { trackId, startSeconds: fitted.start, endSeconds: fitted.end };
}

// Never the text of a range, so the next sync sends what is wanted.
const UNKNOWN = "unknown";

/** Keeps the engine playing the loop of the loaded track, or none, and hears what it plays. */
export function initLoops(transport: Transport, audio: AudioPort | null): () => void {
  useLoops.setState({ byTrack: {}, heard: null, chasing: false, engine: audio !== null });
  // The engine starts with no loop.
  let sent = "null";
  let refused: string | null = null;
  let retry: ReturnType<typeof setTimeout> | undefined;
  let resentAt = Number.NEGATIVE_INFINITY;
  let stopped = false;
  const later = (wait: number) => {
    clearTimeout(retry);
    retry = setTimeout(() => {
      retry = undefined;
      sync();
    }, wait);
  };
  // The engine drops a loop itself on going on to the same track: ask again, never in a burst.
  const dropped = () => {
    if (sent === "null") return;
    // A refused loop keeps its wait; the engine plays none meanwhile.
    if (sent === UNKNOWN && retry !== undefined) {
      sent = "null";
      return;
    }
    refused = sent;
    sent = "null";
    const wait = Math.max(0, resentAt + RETRY_MS - Date.now());
    resentAt = Date.now() + wait;
    if (wait > 0) return later(wait);
    clearTimeout(retry);
    retry = undefined;
    sync();
  };
  const sync = () => {
    const { trackId, driver } = transport.getState();
    const chasing = driver === "chase";
    if (chasing !== useLoops.getState().chasing) useLoops.setState({ chasing });
    // The engine clears its loop when a chase starts; once it ends the loop stays off.
    if (chasing) stopAllLoops();
    const range = trackId && !loopsLocked() ? wanted(trackId) : null;
    const text = JSON.stringify(range);
    if (text === sent || (retry !== undefined && text === refused)) return;
    sent = text;
    audio?.setLoop(range).catch((reason) => {
      console.error("engine_set_loop", reason);
      if (stopped || sent !== text) return;
      // An earlier send may still have been taken after this one went out.
      sent = UNKNOWN;
      refused = text;
      later(RETRY_MS);
    });
  };
  const stops = [
    transport.subscribe(sync),
    useLoops.subscribe(sync),
    useDocument.subscribe(sync),
    // The length comes with the media: a relink or new LTC channels read it again.
    onMediaChange(sync),
    useSession.subscribe(sync),
    useShowMode.subscribe((state, before) => {
      if (state.on && !before.on) stopAllLoops();
      sync();
    }),
    audio?.onTransport((event) => {
      const heard = event.loop && event.trackId ? { trackId: event.trackId, ...event.loop } : null;
      const before = useLoops.getState().heard;
      if (JSON.stringify(heard) !== JSON.stringify(before)) {
        // A loop the engine put back on its own: what it holds is no longer what was sent.
        if (heard && sent === "null") sent = UNKNOWN;
        useLoops.setState({ heard });
        if (!heard && before?.trackId === event.trackId) dropped();
      }
    }) ?? (() => {}),
  ];
  return () => {
    stopped = true;
    clearTimeout(retry);
    for (const stop of stops) stop();
  };
}
