import { act, renderHook, waitFor } from "@testing-library/react";
import { expect, test } from "vitest";
import { MemoryBackend } from "../backend/memory";
import { useDocument } from "../document/store";
import { boot } from "../services";
import { sampleProject } from "../test/app";
import { useTrackMedia } from "./mediaCache";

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
