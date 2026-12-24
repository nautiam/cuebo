import { useEffect } from "react";
import { create } from "zustand";
import { type Backend, isVideoFile, type Track, type VideoSlot } from "../backend/port";
import { useDocument } from "../document/store";
import { forgetMedia, loadSlotFileAgain } from "../project/mediaCache";
import { useSession } from "../project/session";
import { useServices } from "../services";
import { readVideoDurationAgain } from "../timeline/videoDuration";

export const VIDEO_SLOTS: readonly VideoSlot[] = ["aux1", "aux2"];

/** What the shell says about a slot's file: the address to play it from, or that it refused. */
export type VideoSource =
  | { path: string; status: "serving" }
  | { path: string; status: "ready"; url: string }
  | { path: string; status: "refused" };

const key = (trackId: string, slot: VideoSlot) => `${trackId}\n${slot}`;

const useSources = create<{ byKey: Record<string, VideoSource> }>(() => ({ byKey: {} }));
// Each clear starts a new generation; an answer from before it is dropped.
let generation = 0;

/** The shell forgets every served video when a project opens; so does the page. */
export function clearVideoSources(): void {
  generation += 1;
  useSources.setState({ byKey: {} });
}

// The shell runs its commands side by side, so a serve sent before a clear could land after
// it and leave a file of the last project served: the page sends them one at a time.
let queue: Promise<unknown> = Promise.resolve();

function inTurn<T>(task: () => Promise<T>): Promise<T> {
  const run = queue.then(task);
  queue = run.catch(() => {});
  return run;
}

/**
 * Runs `task`, which clears the shell's table (opening a project, or leaving one), after every
 * serve asked for before it. A serve asked for while it runs is dropped once it worked.
 */
export function replacingVideos<T>(task: () => Promise<T>): Promise<T> {
  return inTurn(async () => {
    const result = await task();
    clearVideoSources();
    return result;
  });
}

function put(id: string, source: VideoSource | null): void {
  const byKey = { ...useSources.getState().byKey };
  if (source) byKey[id] = source;
  else delete byKey[id];
  useSources.setState({ byKey });
}

/** The file a slot should play, or null: none, or one that was not found when the project opened. */
export function playablePath(
  track: Track | undefined,
  slot: VideoSlot,
  unverified: readonly string[],
): string | null {
  const path = track?.media[slot]?.absolutePath ?? null;
  return path && !unverified.includes(path) ? path : null;
}

function sync(backend: Backend, tracks: readonly Track[], unverified: readonly string[]): void {
  const wanted = new Map<string, { trackId: string; slot: VideoSlot; path: string }>();
  for (const track of tracks) {
    for (const slot of VIDEO_SLOTS) {
      const path = playablePath(track, slot, unverified);
      if (path && isVideoFile(path))
        wanted.set(key(track.id, slot), { trackId: track.id, slot, path });
    }
  }
  const current = useSources.getState().byKey;
  for (const id of Object.keys(current)) {
    if (wanted.has(id)) continue;
    put(id, null);
    const [trackId = "", slot] = id.split("\n") as [string, VideoSlot];
    void inTurn(() => backend.unserveVideo(trackId, slot)).catch(() => {});
  }
  for (const [id, { trackId, slot, path }] of wanted) {
    if (current[id]?.path === path) continue;
    const started = generation;
    put(id, { path, status: "serving" });
    inTurn(() =>
      started === generation
        ? backend.serveVideo(trackId, slot, path)
        : Promise.reject(new Error("stale")),
    ).then(
      (url) => {
        if (started === generation && useSources.getState().byKey[id]?.path === path) {
          put(id, { path, status: "ready", url });
        }
      },
      () => {
        if (started === generation && useSources.getState().byKey[id]?.path === path) {
          put(id, { path, status: "refused" });
        }
      },
    );
  }
}

/**
 * A file picked for Media 2 or 3 is trusted, and read as it is now: the same path may hold
 * another video. Only this track gets a new address; another one may be playing the file. Called
 * before the edit, so that a track that is only now given the file is not loaded twice.
 */
export function trustSlotFile(trackId: string, path: string): void {
  loadSlotFileAgain(path);
  readSlotFileAgain(path, trackId);
}

/** Without `trackId`, every track that shows the file gets a new address. */
export function readSlotFileAgain(path: string, trackId?: string): void {
  forgetMedia(path);
  readVideoDurationAgain(path);
  const kept = Object.entries(useSources.getState().byKey).filter(
    ([id, source]) =>
      source.path !== path || (trackId !== undefined && !id.startsWith(`${trackId}\n`)),
  );
  useSources.setState({ byKey: Object.fromEntries(kept) });
  // Always a new list, which has `useVideoServing` serve what was taken out.
  useSession.getState().trustPath(path);
}

/** Keeps the shell serving every video file of Media 2 and 3 of the open project, and no other. */
export function useVideoServing(): void {
  const { backend } = useServices();
  const tracks = useDocument((state) => state.document.tracks);
  const unverified = useSession((state) => state.unverifiedPaths);
  // Opening a project clears the table and puts in new tracks, so this runs again then too.
  useEffect(() => {
    sync(backend, tracks, unverified);
  }, [backend, tracks, unverified]);
}

export function useVideoSource(trackId: string | null, slot: VideoSlot | null): VideoSource | null {
  return useSources((state) =>
    trackId && slot ? (state.byKey[key(trackId, slot)] ?? null) : null,
  );
}
