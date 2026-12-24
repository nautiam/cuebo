import { act, renderHook, waitFor } from "@testing-library/react";
import { expect, test } from "vitest";
import { MemoryBackend } from "../backend/memory";
import type { MediaAnalysis } from "../backend/port";
import { useDocument } from "../document/store";
import { boot } from "../services";
import { sampleProject } from "../test/app";
import {
  clearMediaCache,
  forgetMedia,
  useFileMedia,
  useTrackMedia,
  useTracksMedia,
} from "./mediaCache";

async function open(ltcChannels: number[]) {
  const backend = new MemoryBackend();
  await boot(backend, "en");
  const doc = sampleProject(["/music/a.wav"]);
  const [track] = doc.tracks;
  if (!track) throw new Error("no track");
  track.ltcChannels = ltcChannels;
  act(() => {
    useDocument.getState().reset(doc, true);
    useDocument.getState().selectTrack(track.id);
  });
  const view = renderHook(() => useTrackMedia(track.id));
  await waitFor(() => expect(view.result.current.status).toBe("ready"));
  const setChannels = (channels: number[]) =>
    act(() =>
      useDocument
        .getState()
        .change((d) => ({ ...d, tracks: d.tracks.map((t) => ({ ...t, ltcChannels: channels })) })),
    );
  return { backend, track, view, setChannels };
}

test("the waveform is asked for with the channels the track leaves out", async () => {
  const { backend } = await open([2, 1]);
  expect(backend.analyses()).toEqual([["/music/a.wav", [1, 2]]]);
});

test("changing ltcChannels asks for the waveform again; changing only their order does not", async () => {
  const { backend, view, setChannels } = await open([1, 2]);
  expect(backend.analyses()).toHaveLength(1);
  setChannels([2, 1]);
  expect(backend.analyses()).toHaveLength(1);
  setChannels([1]);
  await waitFor(() => expect(backend.analyses()).toHaveLength(2));
  expect(backend.analyses()[1]).toEqual(["/music/a.wav", [1]]);
  await waitFor(() => expect(view.result.current.status).toBe("ready"));
  // Back to a set seen before: it is still known.
  setChannels([2, 1]);
  expect(backend.analyses()).toHaveLength(2);
  expect(view.result.current.status).toBe("ready");
});

test("a track with no ltcChannels field is read as having none", async () => {
  const backend = new MemoryBackend();
  await boot(backend, "en");
  const doc = sampleProject(["/music/a.wav"]);
  const [track] = doc.tracks;
  if (!track) throw new Error("no track");
  (track as { ltcChannels?: number[] }).ltcChannels = undefined;
  act(() => useDocument.getState().reset(doc, true));
  const view = renderHook(() => useTrackMedia(track.id));
  await waitFor(() => expect(view.result.current.status).toBe("ready"));
  expect(backend.analyses()).toEqual([["/music/a.wav", []]]);
});

// Two tracks on the same file and one on another, with every read held until `release`.
async function openHeld() {
  const backend = new MemoryBackend();
  await boot(backend, "en");
  const release = backend.holdAnalyses();
  const doc = sampleProject(["/music/a.wav", "/music/a.wav", "/music/b.wav"]);
  act(() => useDocument.getState().reset(doc, true));
  const ids = doc.tracks.map((track) => track.id);
  const view = renderHook(() => ids.map((id) => useTrackMedia(id).status));
  await waitFor(() => expect(backend.analyses()).toHaveLength(2));
  return { backend, release, ids, view };
}

const settle = () => act(() => new Promise((resolve) => setTimeout(resolve, 0)));

test("a read no track wants any more is cancelled and leaves nothing behind", async () => {
  const { backend, release, ids, view } = await openHeld();
  const [first, second, third] = ids as [string, string, string];
  // a.wav is still on the second track.
  act(() => useDocument.getState().removeTrack(first));
  expect(backend.cancelledAnalyses()).toEqual([]);
  act(() => useDocument.getState().removeTrack(third));
  expect(backend.cancelledAnalyses()).toEqual(["/music/b.wav"]);
  act(() => useDocument.getState().setTrackMedia(second, "/music/c.wav"));
  expect(backend.cancelledAnalyses()).toEqual(["/music/b.wav", "/music/a.wav"]);
  release();
  await waitFor(() => expect(view.result.current).toEqual(["none", "ready", "none"]));
  await settle();
  // Undo brings a.wav back: it is read again, as nothing of the cancelled read was kept.
  act(() => useDocument.getState().undo());
  await waitFor(() => expect(view.result.current).toEqual(["none", "ready", "none"]));
  const read = backend.analyses().map(([path]) => path);
  expect(read).toEqual(["/music/a.wav", "/music/b.wav", "/music/c.wav", "/music/a.wav"]);
});

test("closing the project cancels every read, and a late result is not kept", async () => {
  const { backend, release, view } = await openHeld();
  const { document } = useDocument.getState();
  act(() => {
    clearMediaCache();
    useDocument.getState().reset(sampleProject(), true);
  });
  expect(backend.cancelledAnalyses().sort()).toEqual(["/music/a.wav", "/music/b.wav"]);
  release();
  await settle();
  expect(backend.analyses()).toHaveLength(2);
  act(() => useDocument.getState().reset(document, true));
  expect(view.result.current).toEqual(["loading", "loading", "loading"]);
  await waitFor(() => expect(view.result.current).toEqual(["ready", "ready", "ready"]));
  expect(backend.analyses()).toHaveLength(4);
});

test("forgetting a file during its read starts it again, and the old read lands nowhere", async () => {
  const { backend, release, view } = await openHeld();
  act(() => forgetMedia("/music/a.wav"));
  expect(backend.cancelledAnalyses()).toEqual(["/music/a.wav"]);
  await waitFor(() => expect(backend.analyses()).toHaveLength(3));
  release();
  await waitFor(() => expect(view.result.current).toEqual(["ready", "ready", "ready"]));
});

const A = "/shows/a.cuebo";
const COPY = "/backups/a 2026-12-24 09.00.00.cuebo";

// The show, its backup and a Save As of it have the same track ids and the same files.
async function booted(mediaPaths: (string | null)[]) {
  const backend = new MemoryBackend();
  const doc = sampleProject(mediaPaths);
  const [first] = doc.tracks;
  if (first) {
    const slot = { relativePath: null, offsetSeconds: 0, hidden: false, gainDb: 0, muted: false };
    first.media.aux1 = { ...slot, absolutePath: "/video/two.mp4" };
    first.media.aux2 = { ...slot, absolutePath: "/music/three.wav" };
  }
  backend.seedMedia("/video/two.mp4", { code: "noAudio", message: "no audio" });
  backend.seedProject(A, doc);
  backend.seedProject(COPY, doc, "a");
  const { lifecycle } = await boot(backend, "en");
  const open = (path: string) => act(() => lifecycle.openProject(path));
  await open(A);
  const reads = () =>
    backend
      .analyses()
      .map(([path]) => path)
      .sort();
  return { backend, open, reads };
}

const analysisOf = (frames: number): MediaAnalysis => ({
  sampleRate: 48000,
  channels: 2,
  frames,
  framesPerBucket: 256,
  min: new Float32Array(1),
  max: new Float32Array(1),
  ltcHint: null,
});

const trackAt = (index: number) => useDocument.getState().document.tracks[index];

test.each([
  ["the same file", A],
  ["its backup", COPY],
])("opening %s while the project is open reads its music again, once", async (_, path) => {
  const { open, reads } = await booted(["/music/a.wav", "/music/b.wav"]);
  const view = renderHook(() => useTrackMedia(trackAt(0)?.id ?? null).status);
  await waitFor(() => expect(view.result.current).toBe("ready"));
  await open(path);
  await waitFor(() => expect(view.result.current).toBe("ready"));
  await settle();
  expect(reads()).toEqual(["/music/a.wav", "/music/a.wav"]);
});

test("opening the project again reads the tracks that are not selected too, each once", async () => {
  const { open, reads } = await booted(["/music/a.wav", "/music/b.wav", "/music/b.wav"]);
  const view = renderHook(() =>
    useTracksMedia(useDocument((state) => state.document.tracks)).map((one) => one.status),
  );
  await waitFor(() => expect(view.result.current).toEqual(["ready", "ready", "ready"]));
  await open(A);
  await waitFor(() => expect(view.result.current).toEqual(["ready", "ready", "ready"]));
  await settle();
  expect(reads()).toEqual(["/music/a.wav", "/music/a.wav", "/music/b.wav", "/music/b.wav"]);
});

test("opening the project again reads Media 2 and 3 again, a file without sound included", async () => {
  const { open, reads } = await booted(["/music/a.wav"]);
  const view = renderHook(() => [
    useFileMedia("/video/two.mp4").status,
    useFileMedia("/music/three.wav").status,
  ]);
  await waitFor(() => expect(view.result.current).toEqual(["error", "ready"]));
  await open(A);
  await waitFor(() => expect(view.result.current).toEqual(["error", "ready"]));
  await settle();
  expect(reads()).toEqual([
    "/music/three.wav",
    "/music/three.wav",
    "/video/two.mp4",
    "/video/two.mp4",
  ]);
});

test("another project with the same tracks reads no file only the project before had", async () => {
  const { backend, open, reads } = await booted(["/music/a.wav", "/music/b.wav"]);
  backend.seedProject("/shows/next.cuebo", sampleProject(["/music/a.wav", "/music/c.wav"]));
  const view = renderHook(() =>
    useTracksMedia(useDocument((state) => state.document.tracks)).map((one) => one.status),
  );
  await waitFor(() => expect(view.result.current).toEqual(["ready", "ready"]));
  await open("/shows/next.cuebo");
  await waitFor(() => expect(view.result.current).toEqual(["ready", "ready"]));
  await settle();
  expect(reads()).toEqual(["/music/a.wav", "/music/a.wav", "/music/b.wav", "/music/c.wav"]);
});

test("a read under way when the project opens again is cancelled and does not replace the new one", async () => {
  const { backend, open } = await booted(["/music/a.wav"]);
  const answers: ((analysis: MediaAnalysis) => void)[] = [];
  const signals: (AbortSignal | undefined)[] = [];
  backend.analyzeMedia = (_path, _channels, signal) => {
    signals.push(signal);
    return new Promise((resolve) => answers.push(resolve));
  };
  const view = renderHook(() => useTrackMedia(trackAt(0)?.id ?? null));
  await open(A);
  await waitFor(() => expect(answers).toHaveLength(2));
  expect(signals.map((signal) => signal?.aborted)).toEqual([true, false]);
  await act(async () => answers[1]?.(analysisOf(200)));
  // The shell may answer a cancelled read all the same, and late.
  await act(async () => answers[0]?.(analysisOf(100)));
  expect(view.result.current).toMatchObject({ status: "ready", analysis: { frames: 200 } });
});

test("after opening again a lost file is still missing, and a file that fails is read once", async () => {
  const { backend, open, reads } = await booted([
    "/music/lost.wav",
    "/music/bad.wav",
    "/music/c.wav",
  ]);
  backend.seedMedia("/music/bad.wav", { code: "unsupportedMedia", message: "not audio" });
  backend.seedMedia("/music/c.wav", { code: "io", message: "No such file" });
  const ids = [0, 1, 2].map((index) => trackAt(index)?.id ?? null);
  const view = renderHook(() => ids.map((id) => useTrackMedia(id).status));
  await waitFor(() => expect(view.result.current).toEqual(["ready", "error", "missing"]));
  backend.markMediaMissing("/music/lost.wav");
  await open(A);
  await waitFor(() => expect(view.result.current).toEqual(["missing", "error", "missing"]));
  await settle();
  await settle();
  expect(reads()).toEqual([
    "/music/bad.wav",
    "/music/bad.wav",
    "/music/c.wav",
    "/music/c.wav",
    "/music/lost.wav",
  ]);
});

test("a file put back where it was is read again when the track is linked to it", async () => {
  const { backend } = await booted(["/music/a.wav"]);
  backend.seedMedia("/music/a.wav", { code: "io", message: "No such file" });
  const id = trackAt(0)?.id ?? "";
  const view = renderHook(() => useTrackMedia(id).status);
  await waitFor(() => expect(view.result.current).toBe("missing"));
  backend.seedMedia("/music/a.wav", analysisOf(100));
  act(() => {
    forgetMedia("/music/a.wav");
    useDocument.getState().setTrackMedia(id, "/music/a.wav");
  });
  await waitFor(() => expect(view.result.current).toBe("ready"));
});
