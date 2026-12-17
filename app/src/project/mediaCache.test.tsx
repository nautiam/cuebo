import { act, renderHook, waitFor } from "@testing-library/react";
import { expect, test } from "vitest";
import { MemoryBackend } from "../backend/memory";
import { useDocument } from "../document/store";
import { boot } from "../services";
import { sampleProject } from "../test/app";
import { clearMediaCache, forgetMedia, useTrackMedia } from "./mediaCache";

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
  const { backend, release } = await openHeld();
  act(() => clearMediaCache());
  expect(backend.cancelledAnalyses().sort()).toEqual(["/music/a.wav", "/music/b.wav"]);
  release();
  await settle();
  const fresh = renderHook(() =>
    useTrackMedia(useDocument.getState().document.tracks[2]?.id ?? null),
  );
  expect(fresh.result.current.status).toBe("loading");
  await waitFor(() => expect(fresh.result.current.status).toBe("ready"));
  expect(backend.analyses()).toHaveLength(3);
});

test("forgetting a file during its read starts it again, and the old read lands nowhere", async () => {
  const { backend, release, view } = await openHeld();
  act(() => forgetMedia("/music/a.wav"));
  expect(backend.cancelledAnalyses()).toEqual(["/music/a.wav"]);
  await waitFor(() => expect(backend.analyses()).toHaveLength(3));
  release();
  await waitFor(() => expect(view.result.current).toEqual(["ready", "ready", "ready"]));
});
