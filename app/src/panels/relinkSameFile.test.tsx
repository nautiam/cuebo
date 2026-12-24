import { act, renderHook, screen, waitFor, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { MemoryAudio, MemoryBackend } from "../backend/memory";
import type { EngineTrack, MediaAnalysis } from "../backend/port";
import { useDocument } from "../document/store";
import { trackLength } from "../project/mediaCache";
import { openApp, sampleProject } from "../test/app";
import { useLineUp } from "../timeline/lineUp";
import { setVideoProbe, useVideoDuration } from "../timeline/videoDuration";
import { createTransport } from "../transport";
import { setLoopOn } from "../transport/loop";

afterEach(() => {
  vi.unstubAllGlobals();
  useLineUp.setState({ on: false });
});

const A = "/music/a.wav";
const B = "/music/b.wav";
const LOST = "/music/lost.wav";

function analysis(seconds: number, peak = 0): MediaAnalysis {
  const frames = 48_000 * seconds;
  const buckets = Math.ceil(frames / 256);
  return {
    sampleRate: 48_000,
    channels: 2,
    frames,
    framesPerBucket: 256,
    min: new Float32Array(buckets).fill(-peak),
    max: new Float32Array(buckets).fill(peak),
    ltcHint: null,
  };
}

class ShowBackend extends MemoryBackend {
  override readonly audio: MemoryAudio = new MemoryAudio();
}

// Also after a pick: Done takes what the dialog shows, and that comes a moment later.
const settle = () => act(() => new Promise((resolve) => setTimeout(resolve, 60)));

/** The project opened with its first track playing. */
async function playing(paths: string[]) {
  const backend = new ShowBackend();
  for (const path of [A, B]) backend.seedMedia(path, analysis(60));
  backend.markMediaMissing(LOST);
  const doc = sampleProject(paths);
  for (const track of doc.tracks) track.endOfTrack = "playNext";
  const transport = createTransport(backend, () => 0);
  const app = await openApp(doc, backend, transport);
  const [first = "", second = ""] = doc.tracks.map((track) => track.id);
  const readable = doc.tracks.filter((track) => track.media.main?.absolutePath !== LOST);
  await waitFor(() => {
    for (const track of readable) expect(trackLength(track.id)).not.toBeNull();
  });
  await settle();
  const heard = (trackId: string, status: "playing" | "stopped" = "playing") =>
    act(() => backend.audio.emitTransport({ trackId, status, positionSamples: 48_000 }));
  act(() => transport.play());
  heard(first);
  expect(transport.getState()).toMatchObject({ status: "playing", trackId: first });
  const from = backend.audio.sent.length;
  const edits = backend.audio.sent.filter(([name]) => name === "edit").length;
  /** What the engine was told to load since the track plays: the track and its file. */
  const loads = () =>
    backend.audio.sent.slice(from).flatMap(([name, , track]) => {
      if (name !== "load" && name !== "edit") return [];
      const { id, mediaPath, frames } = track as EngineTrack;
      return [[id, mediaPath, frames]];
    });
  return { ...app, backend, transport, first, second, heard, loads, edits };
}

type Show = Awaited<ReturnType<typeof playing>>;

async function locate({ backend, user }: Show, path: string) {
  await user.click(screen.getByRole("button", { name: "Locate the audio file for lost" }));
  backend.queuePick(path);
  await user.click(
    within(await screen.findByRole("dialog")).getByRole("button", { name: "Locate File…" }),
  );
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  await settle();
}

test("Locate File on another track with the file being played does not stop the music", async () => {
  const show = await playing([A, LOST]);
  act(() => setLoopOn(show.first, true));
  const loops = () => show.backend.audio.sent.filter(([name]) => name === "loop").length;
  const looped = loops();
  await locate(show, A);
  expect(show.loads()).toEqual([]);
  expect(loops()).toBe(looped);
  expect(show.transport.getState()).toMatchObject({ status: "playing", trackId: show.first });
  expect(trackLength(show.second)?.frames).toBe(60 * 48_000);
  // Read again, and found the same: once it stops there is nothing to load.
  expect(show.backend.analyses().filter(([path]) => path === A)).toHaveLength(2);
  show.heard(show.first, "stopped");
  await settle();
  expect(show.loads()).toEqual([]);
});

test("the track dialog, given the file being played for another track, does not stop it", async () => {
  const show = await playing([A, B]);
  await show.user.click(screen.getByRole("button", { name: "Edit" }));
  const dialog = within(await screen.findByRole("dialog"));
  // The engine goes on to the next track by itself while the dialog is open.
  show.heard(show.second);
  expect(show.transport.getState()).toMatchObject({ status: "playing", trackId: show.second });
  await settle();
  const before = show.loads().length;
  show.backend.queuePick(B);
  await show.user.click(dialog.getAllByRole("button", { name: "Choose File…" })[0] as HTMLElement);
  await settle();
  await show.user.click(dialog.getByRole("button", { name: "Done" }));
  await settle();
  expect(useDocument.getState().document.tracks[0]?.media.main?.absolutePath).toBe(B);
  expect(show.loads().slice(before)).toEqual([]);
  expect(show.transport.getState()).toMatchObject({ status: "playing", trackId: show.second });
});

test("the next track's file given to another track leaves it promised, and playing once reached", async () => {
  const show = await playing([A, B, LOST]);
  const from = show.backend.audio.sent.length;
  const release = show.backend.holdAnalyses();
  await locate(show, B);
  const promises = show.backend.audio.sent.slice(from).filter(([name]) => name === "next");
  expect(promises.map(([, next]) => (next as EngineTrack | null)?.id ?? null)).not.toContain(null);
  // The engine gets there before the file is read again.
  show.heard(show.second);
  await settle();
  release();
  await settle();
  expect(show.loads()).toEqual([]);
  expect(show.transport.getState()).toMatchObject({ status: "playing", trackId: show.second });
});

test("a file that changed is new for the track given it, and for the one playing once it stops", async () => {
  const show = await playing([A, LOST]);
  show.backend.seedMedia(A, analysis(30, 0.5));
  await locate(show, A);
  expect(show.loads()).toEqual([]);
  expect(show.transport.getState().status).toBe("playing");
  expect(trackLength(show.first)?.frames).toBe(60 * 48_000);
  expect(trackLength(show.second)?.frames).toBe(30 * 48_000);
  show.heard(show.first, "stopped");
  await settle();
  // Loaded, not edited: that is how the engine is made to look at the file again.
  expect(show.loads()).toEqual([[show.first, A, 30 * 48_000]]);
  expect(show.backend.audio.sent.filter(([name]) => name === "edit")).toHaveLength(show.edits);
  expect(trackLength(show.first)?.frames).toBe(30 * 48_000);
  expect(show.transport.getState()).toMatchObject({ status: "stopped", positionSamples: 48_000 });
});

test("an edit that loads the playing track again keeps the music it has", async () => {
  const show = await playing([A, LOST]);
  show.backend.seedMedia(A, analysis(30, 0.5));
  await locate(show, A);
  act(() => useDocument.getState().setVideoSlot(show.first, "aux1", "/music/other.wav"));
  await settle();
  expect(show.loads()).toEqual([[show.first, A, 60 * 48_000]]);
  expect(show.transport.getState().status).toBe("starting");
});

test("a track that does not play is loaded again with the file it shares", async () => {
  const show = await playing([A, LOST]);
  show.heard(show.first, "stopped");
  show.backend.seedMedia(A, analysis(30, 0.5));
  await locate(show, A);
  expect(show.loads()).toEqual([[show.first, A, 30 * 48_000]]);
  expect(show.transport.getState()).toMatchObject({ status: "stopped", positionSamples: 48_000 });
});

test("the playing track given a file another track has takes it as it is now", async () => {
  const show = await playing([A, B]);
  await waitFor(() => expect(trackLength(show.second)).not.toBeNull());
  show.backend.seedMedia(B, analysis(30, 0.5));
  await show.user.click(screen.getByRole("button", { name: "Edit" }));
  const dialog = within(await screen.findByRole("dialog"));
  show.backend.queuePick(B);
  await show.user.click(dialog.getAllByRole("button", { name: "Choose File…" })[0] as HTMLElement);
  await settle();
  await show.user.click(dialog.getByRole("button", { name: "Done" }));
  await settle();
  expect(trackLength(show.first)?.frames).toBe(30 * 48_000);
  expect(show.loads().at(-1)).toEqual([show.first, B, 30 * 48_000]);
});

test("the engine going on to the next track loads nothing for the changed file left behind", async () => {
  const show = await playing([A, B, LOST]);
  show.backend.seedMedia(A, analysis(30, 0.5));
  await locate(show, A);
  const before = show.loads().length;
  show.heard(show.second);
  await settle();
  expect(show.loads().slice(before)).toEqual([]);
  expect(show.transport.getState()).toMatchObject({ status: "playing", trackId: show.second });
  expect(trackLength(show.first)?.frames).toBe(30 * 48_000);
});

test("a playing track that left its changed file and comes back takes it as it is now", async () => {
  const show = await playing([A, LOST, B]);
  show.backend.seedMedia(A, analysis(30, 0.5));
  await locate(show, A);
  act(() => useDocument.getState().setTrackMedia(show.first, B));
  await settle();
  act(() => useDocument.getState().undo());
  await settle();
  expect(trackLength(show.first)?.frames).toBe(30 * 48_000);
  expect(show.loads().at(-1)).toEqual([show.first, A, 30 * 48_000]);
});

const CLIP = "/v/clip.mp4";

test("the same video picked again is read again from a new address, for that track only", async () => {
  const probes: HTMLVideoElement[] = [];
  setVideoProbe(() => {
    const video = document.createElement("video");
    // jsdom has no media loading.
    video.load = () => {};
    probes.push(video);
    return video;
  });
  const loaded = (video: HTMLVideoElement | undefined, duration: number) => {
    if (!video) throw new Error("no probe");
    Object.defineProperty(video, "duration", { value: duration });
    act(() => void video.dispatchEvent(new Event("loadedmetadata")));
  };
  // The lane is there once the timeline has a width.
  vi.stubGlobal(
    "ResizeObserver",
    class {
      constructor(private readonly tell: ResizeObserverCallback) {}
      observe() {
        const contentRect = { width: 800, height: 200 } as DOMRectReadOnly;
        this.tell([{ contentRect } as ResizeObserverEntry], this as unknown as ResizeObserver);
      }
      unobserve() {}
      disconnect() {}
    },
  );
  useLineUp.setState({ on: true });
  const backend = new MemoryBackend();
  const doc = sampleProject([A, B]);
  const slot = { relativePath: null, offsetSeconds: 0, hidden: false, gainDb: 0, muted: false };
  for (const track of doc.tracks) track.media.aux1 = { ...slot, absolutePath: CLIP };
  const serve = vi.spyOn(backend, "serveVideo");
  const { user } = await openApp(doc, backend);
  await waitFor(() => expect(probes).toHaveLength(1));
  const first = probes[0]?.getAttribute("src");
  loaded(probes[0], 10);
  const length = renderHook(() => useVideoDuration(CLIP, null));
  expect(length.result.current).toBe(10);
  serve.mockClear();

  await user.click(screen.getByRole("button", { name: "Edit" }));
  const dialog = within(await screen.findByRole("dialog"));
  backend.queuePick(CLIP);
  await user.click(dialog.getByRole("button", { name: "Choose a file for Media 2" }));
  await settle();
  await user.click(dialog.getByRole("button", { name: "Done" }));
  await waitFor(() => expect(probes).toHaveLength(2));
  expect(probes[1]?.getAttribute("src")).not.toBe(first);
  loaded(probes[1], 20);
  expect(length.result.current).toBe(20);
  expect(serve.mock.calls).toEqual([[doc.tracks[0]?.id, "aux1", CLIP]]);
});
