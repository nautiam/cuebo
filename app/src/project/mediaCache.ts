import { useEffect } from "react";
import { create } from "zustand";
import type { Backend, BackendError, MediaAnalysis } from "../backend/port";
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
let generation = 0;

export function initMediaCache(target: Backend): void {
  backend = target;
  clearMediaCache();
}

export function clearMediaCache(): void {
  generation += 1;
  useCache.setState({ byPath: {} });
}

/** Drops what is known about one file, so it is read again (after relinking). */
export function forgetMedia(path: string): void {
  const { [path]: _dropped, ...rest } = useCache.getState().byPath;
  useCache.setState({ byPath: rest });
}

function put(path: string, state: MediaState): void {
  useCache.setState({ byPath: { ...useCache.getState().byPath, [path]: state } });
}

function ensure(path: string): void {
  if (!backend || useCache.getState().byPath[path]) return;
  const started = generation;
  put(path, LOADING);
  backend.analyzeMedia(path).then(
    (analysis) => {
      if (started === generation) put(path, { status: "ready", analysis });
    },
    (error: BackendError) => {
      if (started !== generation) return;
      // A file that vanished after the project was opened needs relinking like any missing one.
      put(path, error.code === "io" ? MISSING : { status: "error", error });
    },
  );
}

/** Known only once the track's main media has been read; outside React, for edits. */
export function trackLength(trackId: string): { sampleRate: number; frames: number } | null {
  const track = useDocument.getState().document.tracks.find((other) => other.id === trackId);
  const path = track?.media.main?.absolutePath;
  if (!path || useSession.getState().unverifiedPaths.includes(path)) return null;
  const state = useCache.getState().byPath[path];
  if (state?.status !== "ready") return null;
  return { sampleRate: state.analysis.sampleRate, frames: state.analysis.frames };
}

/** The analysis of a track's main media, started on first use and shared between tracks. */
export function useTrackMedia(trackId: string | null): MediaState {
  const media = useDocument(
    (state) => state.document.tracks.find((track) => track.id === trackId)?.media.main ?? null,
  );
  const missing = useSession(
    (state) => media !== null && state.unverifiedPaths.includes(media.absolutePath),
  );
  const path = media && !missing ? media.absolutePath : null;
  const state = useCache((cache) => (path ? cache.byPath[path] : undefined));
  useEffect(() => {
    if (path) ensure(path);
  }, [path]);

  if (!media) return NONE;
  if (missing) return MISSING;
  return state ?? LOADING;
}
