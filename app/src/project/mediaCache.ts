import { useEffect } from "react";
import { create } from "zustand";
import type { Backend, BackendError, MediaAnalysis, Track } from "../backend/port";
import { useDocument } from "../document/store";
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

const useCache = create<{ byPath: Record<string, MediaState> }>(() => ({ byPath: {} }));

let backend: Backend | null = null;
// Reads under way, by cache key; one dropped from here is cancelled and its result thrown away.
const running = new Map<string, AbortController>();
let unwatch: (() => void) | null = null;

/** The channels a track leaves out, sorted and joined: the same set always gives the same text. */
export function channelsKey(channels: readonly number[] | undefined): string {
  return [...(channels ?? [])].sort((a, b) => a - b).join(",");
}

const cacheKey = (path: string, channels: string) => `${path}\u0000${channels}`;
const channelsOf = (channels: string) => (channels === "" ? [] : channels.split(",").map(Number));

export function initMediaCache(target: Backend): void {
  backend = target;
  clearMediaCache();
  unwatch?.();
  unwatch = useDocument.subscribe((state, before) => {
    if (state.document.tracks !== before.document.tracks) dropUnused(state.document.tracks);
  });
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
}

export function clearMediaCache(): void {
  for (const key of [...running.keys()]) stop(key);
  useCache.setState({ byPath: {} });
}

/** Drops what is known about one file, so it is read again (after relinking). */
export function forgetMedia(path: string): void {
  const prefix = `${path}\u0000`;
  const keys = Object.keys(useCache.getState().byPath).filter((key) => key.startsWith(prefix));
  const reading = keys.filter((key) => running.has(key));
  drop(keys);
  // A track is waiting on these, and its view asks only once.
  for (const key of reading) ensure(path, key.slice(prefix.length));
}

function put(key: string, state: MediaState): void {
  useCache.setState({ byPath: { ...useCache.getState().byPath, [key]: state } });
}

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

export function onMediaChange(listener: () => void): () => void {
  return useCache.subscribe(listener);
}

/** Known only once the track's main media has been read; outside React, for edits. */
export function trackLength(trackId: string): { sampleRate: number; frames: number } | null {
  const track = useDocument.getState().document.tracks.find((other) => other.id === trackId);
  const path = track?.media.main?.absolutePath;
  if (!path || useSession.getState().unverifiedPaths.includes(path)) return null;
  const state = useCache.getState().byPath[cacheKey(path, channelsKey(track?.ltcChannels))];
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
  const state = useCache((cache) => (path ? cache.byPath[cacheKey(path, channels)] : undefined));
  useEffect(() => {
    if (path) ensure(path, channels);
  }, [path, channels]);

  if (!media) return NONE;
  if (missing) return MISSING;
  return state ?? LOADING;
}

/**
 * The analysis of the main media of every track in `tracks`, in order. Each is started on first
 * use, so the engine can be told the length of tracks that are not selected.
 */
export function useTracksMedia(tracks: readonly Track[]): MediaState[] {
  const byPath = useCache((cache) => cache.byPath);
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
  }, [key]);
  return tracks.map((track, index) => {
    const one = wanted[index];
    if (!track.media.main) return NONE;
    if (!one) return MISSING;
    return byPath[cacheKey(one.path, one.channels)] ?? LOADING;
  });
}

/** Media 2 and 3 are read whole: no LTC channel is left out of them. */
export function useFileMedia(path: string | null): MediaState {
  const state = useCache((cache) => (path ? cache.byPath[cacheKey(path, "")] : undefined));
  useEffect(() => {
    if (path) ensure(path, "");
  }, [path]);
  if (!path) return NONE;
  return state ?? LOADING;
}
