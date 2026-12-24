import { useEffect } from "react";
import { create } from "zustand";
import type { Backend, BackendError, MediaAnalysis, ReadFile, Track } from "../backend/port";
import { nextTrackOf } from "../document/nextTrack";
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
  key: string;
  state: MediaState;
}

interface Cache {
  byPath: Record<string, MediaState>;
  /**
   * What each track keeps while its file is read again. The playing one would stop without it, and
   * the next one would no longer be promised to the engine.
   */
  held: Record<string, Held>;
  /** Each step up has the loaded track loaded again, for the engine to look at its files. */
  loads: number;
}

const useCache = create<Cache>(() => ({ byPath: {}, held: {}, loads: 0 }));

let backend: Backend | null = null;
let transport: Transport | null = null;
/** The playing track that is to be loaded again once it no longer plays. */
let owed: string | null = null;
/** How often the user picked a file so far. */
let picks = 0;
/** By path, what the engine had said before the file was read again here: no news any more. */
const outdated = new Map<string, string>();
// Reads under way, by cache key; one dropped from here is cancelled and its result thrown away.
const running = new Map<string, AbortController>();
/** What was read of a file before the read under way, by cache key; stays here if that fails. */
const lastGood = new Map<string, MediaState>();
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
    if (owed || Object.keys(useCache.getState().held).length > 0) queueMicrotask(settle);
  });
  const stopStatus = useEngineStatus.subscribe(() => {
    for (const file of [engineFile(), nextFile()]) {
      const known = file && outdated.get(file.path);
      if (known && !engineHas(file.path, known)) outdated.delete(file.path);
    }
    if (Object.keys(useCache.getState().held).length > 0) queueMicrotask(settle);
  });
  unwatch = () => {
    stopDocument();
    stopTransport();
    stopStatus();
  };
}

/** The key of a track's main media, or null without one. */
function mainKey(track: Track | undefined): string | null {
  const path = track?.media.main?.absolutePath;
  return path ? cacheKey(path, channelsKey(track.ltcChannels)) : null;
}

function shown(cache: Cache, trackId: string | null, key: string): MediaState | undefined {
  const held = trackId ? cache.held[trackId] : undefined;
  return held?.key === key ? held.state : cache.byPath[key];
}

/** Under a chase the timecode may go on at any moment, so what stands counts as playing. */
export function mayPlay(playing: Transport): boolean {
  const { status, driver, refused } = playing.getState();
  return status === "playing" || (status === "starting" && !refused) || driver === "chase";
}

/**
 * Gives each track the new read of its file: the playing one only once it no longer plays, and the
 * next one only when the engine has read that version ahead, since it goes on with what it has.
 */
function settle(): void {
  if (!transport) return;
  const { trackId, refused, sampleRate } = transport.getState();
  const plays = mayPlay(transport);
  const { byPath, held, loads } = useCache.getState();
  // Another track is loaded: loading this one again will look at its files by itself.
  if (owed !== trackId) owed = null;
  const nextId = nextTrackOf(useDocument.getState().document, trackId)?.id;
  const kept: Record<string, Held> = {};
  for (const [id, one] of Object.entries(held)) {
    const now = byPath[one.key];
    if (!now || now.status === "loading") kept[id] = one;
    else if (id === nextId && otherVersionNext(one.key, now)) kept[id] = one;
    else if (id !== trackId || sameRead(one.state, now)) continue;
    else if (plays && !cannotPlay(one, now)) kept[id] = one;
    else if (now.status === "ready" && !engineRead(one.key, now.analysis)) owed = id;
  }
  const again = owed !== null && !plays && !kept[owed];
  if (again) {
    outdate(engineFile());
    owed = null;
  }
  if (again || Object.keys(kept).length < Object.keys(held).length) {
    useCache.setState({ held: kept, loads: again ? loads + 1 : loads });
  }
  // The file was read, and there is nothing new to load the track with.
  if (refused && trackId && !again && !kept[trackId]) {
    if (trackLength(trackId)?.sampleRate === sampleRate) transport.pause();
  }
}

/** Whether the file of a track is being read again, or is about to be. */
export function rereads(trackId: string): boolean {
  return keepsVersion(trackId) || otherVersionPlays(trackId);
}

/** Whether a track keeps what it had while its file is read again. */
export function keepsVersion(trackId: string | null): boolean {
  return trackId !== null && !!useCache.getState().held[trackId];
}

/** The engine has the new file and refuses it at the old sample rate: no sound is cut. */
function cannotPlay({ key, state }: Held, now: MediaState): boolean {
  if (state.status !== "ready" || now.status !== "ready") return false;
  return state.analysis.sampleRate !== now.analysis.sampleRate && engineRead(key, now.analysis);
}

/** Whether the engine has the version of the file that `analysis` was made of. */
function engineRead(key: string, analysis: MediaAnalysis): boolean {
  const file = engineFile();
  return !!file && key.startsWith(`${file.path}\u0000`) && file.stamp === analysis.stamp;
}

/**
 * Gone on to its next track, the engine tells the files first and the track after: until then the
 * file read ahead is the one it plays.
 */
function otherVersionNext(key: string, now: MediaState): boolean {
  const stamp = stampOf(now);
  const file = [nextFile(), engineFile()].find((one) => one && key.startsWith(`${one.path}\u0000`));
  return !!file && !!stamp && file.stamp !== stamp;
}

function engineHas(path: string, stamp: string): boolean {
  return [engineFile(), nextFile()].some((file) => file?.path === path && file.stamp === stamp);
}

function engineFile(): ReadFile | null {
  return useEngineStatus.getState().status?.files?.[0] ?? null;
}

function nextFile(): ReadFile | null {
  return useEngineStatus.getState().status?.nextFile ?? null;
}

function outdate(file: ReadFile | null): void {
  if (file) outdated.set(file.path, file.stamp);
}

/** Whether the engine has another version of a file than `stamp`, which was not known at its last read. */
export function isNews(file: ReadFile, stamp: string): boolean {
  return file.stamp !== stamp && outdated.get(file.path) !== file.stamp;
}

function sameRead(before: MediaState, now: MediaState): boolean {
  if (before.status !== "ready" || now.status !== "ready") return false;
  const [a, b] = [before.analysis, now.analysis];
  if (a.stamp && b.stamp) return a.stamp === b.stamp;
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
  for (const key of lastGood.keys()) if (!wanted.has(key)) lastGood.delete(key);
  const held = Object.entries(useCache.getState().held);
  const kept = held.filter(
    ([id, one]) => mainKey(tracks.find((track) => track.id === id)) === one.key,
  );
  if (kept.length < held.length) useCache.setState({ held: Object.fromEntries(kept) });
}

export function clearMediaCache(): void {
  for (const key of [...running.keys()]) stop(key);
  lastGood.clear();
  owed = null;
  outdated.clear();
  useCache.setState({ byPath: {}, held: {} });
}

/**
 * Drops what is known about one file, so it is read again (after relinking). Tracks that have the
 * file keep what they show until then. Called before the edit that gives a track the file: that
 * one has nothing to keep.
 */
export function forgetMedia(path: string): void {
  hold(path);
  outdated.delete(path);
  for (const file of [nextFile(), engineFile()]) if (file?.path === path) outdate(file);
  const { byPath } = useCache.getState();
  for (const key of keysOf(path)) {
    const state = byPath[key];
    if (state?.status === "ready") lastGood.set(key, state);
  }
  drop(keysOf(path));
}

/** `forgetMedia` for a file the user picked. */
export function forgetPicked(path: string): void {
  picks += 1;
  forgetMedia(path);
}

export function picksSoFar(): number {
  return picks;
}

/** Reads the files of a track once more whose last read failed: when it is chosen again. */
export function readFailedAgain(trackId: string | null): void {
  const track = useDocument.getState().document.tracks.find((other) => other.id === trackId);
  if (!track) return;
  const { main, aux1, aux2 } = track.media;
  const { byPath } = useCache.getState();
  const failed = (key: string) => {
    const status = byPath[key]?.status;
    return status === "error" || status === "missing" || (status === "ready" && lastGood.has(key));
  };
  const paths = new Set([main, aux1, aux2].flatMap((ref) => ref?.absolutePath ?? []));
  for (const path of paths) if (keysOf(path).some(failed)) forgetMedia(path);
}

/**
 * Has the engine look again at a file of Media 2 or 3 that the loaded track uses already: its path
 * stays, so nothing else tells the engine. Waits until the track no longer plays.
 */
export function loadSlotFileAgain(path: string): void {
  picks += 1;
  const trackId = transport?.getState().trackId;
  const track = useDocument.getState().document.tracks.find((other) => other.id === trackId);
  if (!track || ![track.media.aux1, track.media.aux2].some((aux) => aux?.absolutePath === path)) {
    return;
  }
  owed = track.id;
  queueMicrotask(settle);
}

function keysOf(path: string): string[] {
  return Object.keys(useCache.getState().byPath).filter((key) => key.startsWith(`${path}\u0000`));
}

/** The versions of a file as last read, whatever a track still keeps. */
export function stampsOf(path: string): string[] {
  return keysOf(path).flatMap((key) => stampOf(useCache.getState().byPath[key]) ?? []);
}

/**
 * Whether the engine plays another version of the track's music than the one last read here. One
 * that could not be read waits until its track is chosen again.
 */
export function otherVersionPlays(trackId: string | null): boolean {
  const track = useDocument.getState().document.tracks.find((other) => other.id === trackId);
  const key = mainKey(track);
  const stamp = key && !lastGood.has(key) && stampOf(useCache.getState().byPath[key]);
  const file = engineFile();
  if (!stamp || !file || file.path !== track?.media.main?.absolutePath) return false;
  return isNews(file, stamp);
}

function stampOf(state: MediaState | undefined): string | null {
  return state?.status === "ready" ? (state.analysis.stamp ?? null) : null;
}

function hold(path: string): void {
  const cache = useCache.getState();
  const held = { ...cache.held };
  for (const track of useDocument.getState().document.tracks) {
    const key = mainKey(track);
    if (!key || track.media.main?.absolutePath !== path) continue;
    const state = shown(cache, track.id, key);
    if (state?.status === "ready") held[track.id] = { key, state };
  }
  useCache.setState({ held });
}

function put(key: string, state: MediaState): void {
  const { byPath, held } = useCache.getState();
  useCache.setState({ byPath: { ...byPath, [key]: state } });
  if (Object.keys(held).length > 0) queueMicrotask(settle);
}

// The hooks below ask again whenever what they show is gone from the cache: a project opened
// again, or a file linked again, may leave the path as it was.
function ensure(path: string, channels: string): void {
  const key = cacheKey(path, channels);
  if (!backend || useCache.getState().byPath[key]) return;
  const reading = new AbortController();
  running.set(key, reading);
  put(key, LOADING);
  const current = () => {
    if (running.get(key) !== reading) return false;
    running.delete(key);
    return true;
  };
  backend.analyzeMedia(path, channelsOf(channels), reading.signal).then(
    (analysis) => {
      if (!current()) return;
      lastGood.delete(key);
      put(key, { status: "ready", analysis });
    },
    (error: BackendError) => {
      if (!current()) return;
      // A file that vanished after the project was opened needs relinking like any missing one.
      const failed: MediaState = error.code === "io" ? MISSING : { status: "error", error };
      // One that another program is still writing keeps its track as it was.
      put(key, lastGood.get(key) ?? failed);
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
  const read = useCache((cache) => (path ? cache.byPath[cacheKey(path, channels)] : undefined));
  useEffect(() => {
    if (path && !read) ensure(path, channels);
  }, [path, channels, read]);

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
