import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { MemoryAudio, MemoryBackend } from "../backend/memory";
import { trackLength, useTrackMedia } from "../project/mediaCache";
import { boot } from "../services";
import { openTrack, songProject } from "../test/cues";
import { setLoopOn, setLoopPoint, useLoops } from "../transport/loop";
import { createMockTransport } from "../transport/mock";
import type { Transport } from "../transport/port";
import { LOOP_STATE_EVERY_MS } from "./loopState";

class Backend extends MemoryBackend {
  override readonly audio = new MemoryAudio();
}

let backend: Backend;
let transport: Transport;

beforeEach(() => {
  backend = new Backend();
  vi.spyOn(backend.audio, "setLoop").mockResolvedValue();
  transport = createMockTransport(() => 0);
});

const loaded = () => transport.getState().trackId ?? "";
const states = () => backend.audio.loopStates;
const end = () => {
  const length = trackLength(loaded());
  return length ? length.frames / length.sampleRate : Number.NaN;
};

test("with no track loaded the state is off at 0 and 0", async () => {
  await boot(backend, "en", transport);
  expect(states()).toEqual([{ on: false, startSeconds: 0, endSeconds: 0 }]);
});

test("a loop changed fast goes out once in each 100 ms, always ending on its last value", async () => {
  await openTrack(songProject(1), transport, 0, backend);
  await waitFor(() =>
    expect(states().at(-1)).toEqual({ on: false, startSeconds: 0, endSeconds: end() }),
  );
  vi.useFakeTimers();
  try {
    await act(() => vi.advanceTimersByTimeAsync(LOOP_STATE_EVERY_MS));
    const before = states().length;
    act(() => setLoopPoint(loaded(), "a", 1));
    expect(states().slice(before)).toEqual([{ on: false, startSeconds: 1, endSeconds: end() }]);
    act(() => {
      setLoopPoint(loaded(), "b", 3);
      setLoopPoint(loaded(), "b", 4);
    });
    await act(() => vi.advanceTimersByTimeAsync(LOOP_STATE_EVERY_MS / 2));
    act(() => setLoopPoint(loaded(), "b", 5));
    expect(states()).toHaveLength(before + 1);
    await act(() => vi.advanceTimersByTimeAsync(LOOP_STATE_EVERY_MS / 2));
    expect(states().slice(before + 1)).toEqual([{ on: false, startSeconds: 1, endSeconds: 5 }]);
    // Nothing changed since: nothing more goes out.
    await act(() => vi.advanceTimersByTimeAsync(LOOP_STATE_EVERY_MS * 3));
    expect(states()).toHaveLength(before + 2);
  } finally {
    vi.useRealTimers();
  }
});

test("the loop is on once the engine plays it", async () => {
  await openTrack(songProject(1), transport, 0, backend);
  act(() => {
    setLoopPoint(loaded(), "a", 1);
    setLoopPoint(loaded(), "b", 2);
    setLoopOn(loaded(), true);
  });
  await waitFor(() =>
    expect(states().at(-1)).toEqual({ on: false, startSeconds: 1, endSeconds: 2 }),
  );
  act(() =>
    backend.audio.emitTransport({
      trackId: loaded(),
      loop: { startSeconds: 1, endSeconds: 2 },
    }),
  );
  expect(useLoops.getState().heard?.trackId).toBe(loaded());
  await waitFor(() =>
    expect(states().at(-1)).toEqual({ on: true, startSeconds: 1, endSeconds: 2 }),
  );
});

test("loading another track sends its loop, and unloading sends 0 and 0", async () => {
  const doc = songProject(2);
  await openTrack(doc, transport, 0, backend);
  const second = doc.tracks[1]?.id ?? "";
  const media = renderHook(() => useTrackMedia(second));
  await waitFor(() => expect(media.result.current.status).toBe("ready"));
  media.unmount();
  act(() => setLoopPoint(second, "a", 2));
  const loadTrack = (id: string) =>
    act(() =>
      transport.load({
        id,
        sampleRate: 48000,
        frames: 2880000,
        preRollSamples: 0,
        mediaPath: null,
        frameRate: "30",
        offsetFrames: 0,
        ltcChannels: [],
        mainGainDb: 0,
        aux: [null, null],
      }),
    );
  loadTrack(second);
  await waitFor(() =>
    expect(states().at(-1)).toEqual({ on: false, startSeconds: 2, endSeconds: end() }),
  );
  loadTrack(doc.tracks[0]?.id ?? "");
  await waitFor(() =>
    expect(states().at(-1)).toEqual({ on: false, startSeconds: 0, endSeconds: end() }),
  );
  act(() => transport.load(null));
  await waitFor(() =>
    expect(states().at(-1)).toEqual({ on: false, startSeconds: 0, endSeconds: 0 }),
  );
});
