import { useEffect } from "react";
import { create } from "zustand";
import type { Backend, BackendError, MediaAnalysis, ReadFile, Track } from "../backend/port";
import { useDocument } from "../document/store";
import { useEngineStatus } from "../transport/engineStatus";
import type { Transport } from "../transport/port";
import { useSession } from "./session";

export type MediaState =
  | { status: "none" }
  | { status: "loading" }
  | { status: "ready"; analysis: MediaAnalysis }
  | { status: "error"; error: BackendError }
  | { status: "missing" };

const NONE: MediaState = { status: "none" };
const LOADING: MediaState = { status: "loading" };
const MISSING: MediaState = { status: "missing" };

interface Held {
  trackId: string;
  key: string;
  state: MediaState;
}

interface Cache {
  byPath: Record<string, MediaState>;
  /** What the playing track keeps while its file is read again: losing it would stop the music. */
  held: Held | null;
  /** Each step up has the loaded track loaded again, for the engine to look at its files. */
  loads: number;
}

const useCache = create<Cache>(() => ({ byPath: {}, held: null, loads: 0 }));

let backend: Backend | null = null;
let transport: Transport | null = null;
/** The playing track that is to be loaded again once it no longer plays. */
let owed: string | null = null;
/** What the engine had said before the file was read again here: that is no news any more. */
let outdated: ReadFile | null = null;
// Reads under way, by cache key; one dropped from here is cancelled and its result thrown away.
const running = new Map<string, AbortController>();
let unwatch: (() => void) | null = null;

/** The channels a track leaves out, sorted and joined: the same set always gives the same text. */
export function channelsKey(channels: readonly number[] | undefined): string {
  return [...(channels ?? [])].sort((a, b) => a - b).join(",");
}

const cacheKey = (path: string, channels: string) => `${path}\u0000${channels}`;
const channelsOf = (channels: string) => (channels === "" ? [] : channels.split(",").map(Number));

export function initMediaCache(target: Backend, playing: Transport): void {
  backend = target;
  transport = playing;
  clearMediaCache();
  unwatch?.();
  const stopDocument = useDocument.subscribe((state, before) => {
    if (state.document.tracks !== before.document.tracks) dropUnused(state.document.tracks);
  });
  // An edit that plays on goes through "stopped" for a moment, so what is left after it counts.
  const stopTransport = playing.subscribe(() => {
    if (useCache.getState().held || owed) queueMicrotask(settle);
  });
  unwatch = () => {
    stopDocument();
    stopTransport();
  };
}

/** The key of a track's main media, or null without one. */
function mainKey(track: Track | undefined): string | null {
  const path = track?.media.main?.absolutePath;
  return path ? cacheKey(path, channelsKey(track.ltcChannels)) : null;
}

function shown(cache: Cache, trackId: string | null, key: string): MediaState | undefined {
  const { held } = cache;
  return held?.trackId === trackId && held.key === key ? held.state : cache.byPath[key];
}

/** Once the track no longer plays: what it kept gives way to its file as it is now. */
function settle(): void {
  if (!transport) return;
  const { trackId, status } = transport.getState();
  let { held, loads, byPath } = useCache.getState();
  // Another track is loaded: loading this one again will look at its files by itself.
  if (held?.trackId !== trackId) held = null;
  if (owed !== trackId) owed = null;
  if (status !== "playing" && status !== "starting") {
    const now = held && byPath[held.key];
    if (now?.status === "loading") return;
    if (held && now?.status === "ready" && !engineRead(held.key, now.analysis)) owed = trackId;
    held = null;
    if (owed) {
      outdated = engineFile();
      loads += 1;
    }
    owed = null;
  }
  const before = useCache.getState();
  if (held !== before.held || loads !== before.loads) useCache.setState({ held, loads });
}

/** Whether the engine has the version of the file that `analysis` was made of. */
function engineRead(key: string, analysis: MediaAnalysis): boolean {
  const file = engineFile();
  return !!file && key.startsWith(`${file.path}\u0000`) && file.stamp === analysis.stamp;
}

function engineFile(): ReadFile | null {
  return useEngineStatus.getState().status?.files?.[0] ?? null;
}

function sameAnalysis(a: MediaAnalysis, b: MediaAnalysis): boolean {
  return (
    a.sampleRate === b.sampleRate &&
    a.channels === b.channels &&
    a.frames === b.frames &&
    a.min.length === b.min.length &&
    a.min.every((value, index) => value === b.min[index]) &&
    a.max.every((value, index) => value === b.max[index])
  );
}

function stop(key: string): void {
  running.get(key)?.abort();
  running.delete(key);
}

function drop(keys: readonly string[]): void {
  if (keys.length === 0) return;
  for (const key of keys) stop(key);
  const gone = new Set(keys);
  const kept = Object.entries(useCache.getState().byPath).filter(([key]) => !gone.has(key));
  useCache.setState({ byPath: Object.fromEntries(kept) });
}

// A read no track wants any more (its track deleted, its slot given another file) is stopped.
function dropUnused(tracks: readonly Track[]): void {
  const wanted = new Set<string>();
  for (const track of tracks) {
    const { main, aux1, aux2 } = track.media;
    if (main) wanted.add(cacheKey(main.absolutePath, channelsKey(track.ltcChannels)));
    for (const aux of [aux1, aux2]) if (aux) wanted.add(cacheKey(aux.absolutePath, ""));
  }
  drop([...running.keys()].filter((key) => !wanted.has(key)));
  const { held } = useCache.getState();
  if (held && mainKey(tracks.find((track) => track.id === held.trackId)) !== held.key) {
    useCache.setState({ held: null });
  }
}

export function clearMediaCache(): void {
  for (const key of [...running.keys()]) stop(key);
  owed = null;
  outdated = null;
  useCache.setState({ byPath: {}, held: null });
}

/**
 * Drops what is known about one file, so it is read again (after relinking). Called before the
 * edit that gives a track the file: the playing track is looked up as the engine has it.
 */
export function forgetMedia(path: string): void {
  hold(path);
  const file = engineFile();
  if (file?.path === path) outdated = file;
  drop(keysOf(path));
}

/**
 * Has the engine look again at a file of Media 2 or 3 that the loaded track uses already: its path
 * stays, so nothing else tells the engine. Waits until the track no longer plays.
 */
export function loadSlotFileAgain(path: string): void {
  const trackId = transport?.getState().trackId;
  const track = useDocument.getState().document.tracks.find((other) => other.id === trackId);
  if (!track || ![track.media.aux1, track.media.aux2].some((aux) => aux?.absolutePath === path)) {
    return;
  }
  owed = track.id;
  queueMicrotask(settle);
}

/** As `forgetMedia`, but what is known stays until the new read ends: the next track stays promised. */
export function readMediaAgain(path: string): void {
  for (const key of keysOf(path)) {
    if (useCache.getState().byPath[key]?.status !== "ready") continue;
    stop(key);
    read(key);
  }
}

function keysOf(path: string): string[] {
  return Object.keys(useCache.getState().byPath).filter((key) => key.startsWith(`${path}\u0000`));
}

/** The versions of a file that are shown for tracks other than what the playing one keeps. */
export function stampsOf(path: string): string[] {
  return keysOf(path).flatMap((key) => stampOf(useCache.getState().byPath[key]) ?? []);
}

/** Whether the engine plays another version of the track's music than the one shown. */
export function otherVersionPlays(trackId: string | null): boolean {
  const track = useDocument.getState().document.tracks.find((other) => other.id === trackId);
  const key = mainKey(track);
  const stamp = key && stampOf(shown(useCache.getState(), trackId, key));
  const file = engineFile();
  if (!stamp || file?.path !== track?.media.main?.absolutePath) return false;
  if (file?.path === outdated?.path && file?.stamp === outdated?.stamp) return false;
  return file?.stamp !== stamp;
}

function stampOf(state: MediaState | undefined): string | null {
  return state?.status === "ready" ? (state.analysis.stamp ?? null) : null;
}

function hold(path: string): void {
  const { trackId = null, status = "stopped" } = transport?.getState() ?? {};
  if (!trackId || status === "stopped" || !trackLength(trackId)) return;
  const track = useDocument.getState().document.tracks.find((other) => other.id === trackId);
  const key = mainKey(track);
  if (!key || track?.media.main?.absolutePath !== path) return;
  const state = shown(useCache.getState(), trackId, key);
  if (state) useCache.setState({ held: { trackId, key, state } });
}

function put(key: string, state: MediaState): void {
  const { byPath } = useCache.getState();
  let { held } = useCache.getState();
  held ??= heldBy(key, byPath[key]);
  const same =
    held?.key === key &&
    held.state.status === "ready" &&
    state.status === "ready" &&
    sameAnalysis(held.state.analysis, state.analysis);
  if (same) held = null;
  useCache.setState({ byPath: { ...byPath, [key]: state }, held });
  if (held) queueMicrotask(settle);
}

/** A read that ends after the engine moved on to its track must not change what is playing. */
function heldBy(key: string, state: MediaState | undefined): Held | null {
  const { trackId = null, status = "stopped" } = transport?.getState() ?? {};
  if (!trackId || status === "stopped" || state?.status !== "ready") return null;
  const track = useDocument.getState().document.tracks.find((other) => other.id === trackId);
  return mainKey(track) === key ? { trackId, key, state } : null;
}

// The hooks below ask again whenever what they show is gone from the cache: a project opened
// again, or a file linked again, may leave the path as it was.
function ensure(path: string, channels: string): void {
  const key = cacheKey(path, channels);
  if (!backend || useCache.getState().byPath[key]) return;
  put(key, LOADING);
  read(key);
}

function read(key: string): void {
  if (!backend) return;
  const [path = "", channels = ""] = key.split("\u0000");
  const reading = new AbortController();
  running.set(key, reading);
  const current = () => {
    if (running.get(key) !== reading) return false;
    running.delete(key);
    return true;
  };
  backend.analyzeMedia(path, channelsOf(channels), reading.signal).then(
    (analysis) => {
      if (current()) put(key, { status: "ready", analysis });
    },
    (error: BackendError) => {
      if (!current()) return;
      // A file that vanished after the project was opened needs relinking like any missing one.
      put(key, error.code === "io" ? MISSING : { status: "error", error });
    },
  );
}

/** Raw samples of a file, mixed as its waveform for a track leaving out `channels` was. */
export function readMediaWindow(
  path: string,
  channels: readonly number[] | undefined,
  startFrame: number,
  frames: number,
  signal?: AbortSignal,
): Promise<Float32Array> {
  if (!backend) return Promise.reject({ code: "io", message: "no backend" } satisfies BackendError);
  return backend.readWindow(path, channelsOf(channelsKey(channels)), startFrame, frames, signal);
}

/** Steps up when the loaded track is to be loaded again; see `useTransportSync`. */
export function useMediaLoads(): number {
  return useCache((cache) => cache.loads);
}

export function onMediaChange(listener: () => void): () => void {
  return useCache.subscribe(listener);
}

/** Known only once the track's main media has been read; outside React, for edits. */
export function trackLength(trackId: string): { sampleRate: number; frames: number } | null {
  const track = useDocument.getState().document.tracks.find((other) => other.id === trackId);
  const path = track?.media.main?.absolutePath;
  if (!path || useSession.getState().unverifiedPaths.includes(path)) return null;
  const key = cacheKey(path, channelsKey(track?.ltcChannels));
  const state = shown(useCache.getState(), trackId, key);
  if (state?.status !== "ready") return null;
  return { sampleRate: state.analysis.sampleRate, frames: state.analysis.frames };
}

/** The analysis of a track's main media, started on first use and shared between tracks. */
export function useTrackMedia(trackId: string | null): MediaState {
  const media = useDocument(
    (state) => state.document.tracks.find((track) => track.id === trackId)?.media.main ?? null,
  );
  // Text, so the order of the channels does not matter and a new list of the same ones is no change.
  const channels = useDocument((state) =>
    channelsKey(state.document.tracks.find((track) => track.id === trackId)?.ltcChannels),
  );
  const missing = useSession(
    (state) => media !== null && state.unverifiedPaths.includes(media.absolutePath),
  );
  const path = media && !missing ? media.absolutePath : null;
  const state = useCache((cache) =>
    path ? shown(cache, trackId, cacheKey(path, channels)) : undefined,
  );
  useEffect(() => {
    if (path && !state) ensure(path, channels);
  }, [path, channels, state]);

  if (!media) return NONE;
  if (missing) return MISSING;
  return state ?? LOADING;
}

/**
 * The analysis of the main media of every track in `tracks`, in order. Each is started on first
 * use, so the engine can be told the length of tracks that are not selected.
 */
export function useTracksMedia(tracks: readonly Track[]): MediaState[] {
  const cache = useCache();
  const { byPath } = cache;
  const unverified = useSession((state) => state.unverifiedPaths);
  const wanted = tracks.map((track) => {
    const path = track.media.main?.absolutePath ?? null;
    return path && !unverified.includes(path)
      ? { path, channels: channelsKey(track.ltcChannels) }
      : null;
  });
  const key = JSON.stringify(wanted);
  // biome-ignore lint/correctness/useExhaustiveDependencies: `key` is what `wanted` says
  useEffect(() => {
    for (const one of wanted) if (one) ensure(one.path, one.channels);
  }, [key, byPath]);
  return tracks.map((track, index) => {
    const one = wanted[index];
    if (!track.media.main) return NONE;
    if (!one) return MISSING;
    return shown(cache, track.id, cacheKey(one.path, one.channels)) ?? LOADING;
  });
}

/** Media 2 and 3 are read whole: no LTC channel is left out of them. */
export function useFileMedia(path: string | null): MediaState {
  const state = useCache((cache) => (path ? cache.byPath[cacheKey(path, "")] : undefined));
  useEffect(() => {
    if (path && !state) ensure(path, "");
  }, [path, state]);
  if (!path) return NONE;
  return state ?? LOADING;
}
