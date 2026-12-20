import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { MemoryAudio, MemoryBackend } from "../backend/memory";
import type { FrameRate, TransportDriver } from "../backend/port";
import { useDocument } from "../document/store";
import { runOscCommand } from "../osc/commands";
import { LOOP_STATE_EVERY_MS } from "../osc/loopState";
import { forgetMedia, trackLength, useTrackMedia } from "../project/mediaCache";
import type { Services } from "../services";
import { runAction } from "../shortcuts/actions";
import { effectiveKeymap } from "../shortcuts/bindings";
import { matchAction } from "../shortcuts/keymap";
import { resetShowMode, setShowMode } from "../show/showMode";
import { openTrack, songProject } from "../test/cues";
import { fitLoop, initLoops, loopFor, useLoops } from "./loop";
import { createMockTransport } from "./mock";
import type { Transport, TransportState } from "./port";

class WithAudio extends MemoryBackend {
  override readonly audio = new MemoryAudio();
}

// The mock transport always follows the app; this one can be put into a chase.
function chasingTransport() {
  const mock = createMockTransport(() => 0);
  const listeners = new Set<(state: TransportState) => void>();
  let driver: TransportDriver = "app";
  const getState = () => ({ ...mock.getState(), driver });
  const transport: Transport = {
    ...mock,
    getState,
    subscribe(listener) {
      listeners.add(listener);
      const stop = mock.subscribe(() => listener(getState()));
      return () => {
        listeners.delete(listener);
        stop();
      };
    },
  };
  const setDriver = (next: TransportDriver) => {
    driver = next;
    for (const listener of [...listeners]) listener(getState());
  };
  return { transport, setDriver };
}

const RATE = 48000;
const PER_FRAME = 1600; // 48 kHz at 30 fps

let backend: WithAudio;
let shell: ReturnType<typeof chasingTransport>;
let reach: Pick<Services, "transport" | "lifecycle" | "backend">;

async function open(tracks = 1) {
  const doc = songProject(tracks);
  await openTrack(doc, shell.transport, 0, backend);
  return doc;
}

const run = (action: Parameters<typeof runAction>[0]) => act(() => runAction(action, reach));
const at = (frame: number) => act(() => shell.transport.seek(frame * PER_FRAME));
const loaded = () => shell.transport.getState().trackId ?? "";
// The memory engine refuses a track it was not loaded with; the mock transport loads none.
const loops = () => vi.mocked(backend.audio.setLoop).mock.calls.map(([range]) => range);
const lastLoop = () => loops().at(-1);

beforeEach(() => {
  resetShowMode();
  backend = new WithAudio();
  vi.spyOn(backend.audio, "setLoop").mockResolvedValue();
  shell = chasingTransport();
  reach = { transport: shell.transport, lifecycle: {} as Services["lifecycle"], backend };
});

test("[ and ] set A and B at the playhead's frame, and \\ plays the loop", async () => {
  await open();
  at(30);
  act(() => shell.transport.seek(30 * PER_FRAME + 700));
  run("setLoopStart");
  at(90);
  run("setLoopEnd");
  expect(loopFor(loaded())).toEqual({ a: 1, b: 3, on: false });
  expect(lastLoop() ?? null).toBeNull();
  run("toggleLoop");
  expect(loopFor(loaded()).on).toBe(true);
  expect(lastLoop()).toEqual({ trackId: loaded(), startSeconds: 1, endSeconds: 3 });
  run("toggleLoop");
  expect(lastLoop()).toBeNull();
});

test("B set before A swaps the two", async () => {
  await open();
  at(90);
  run("setLoopStart");
  at(30);
  run("setLoopEnd");
  expect(loopFor(loaded())).toMatchObject({ a: 1, b: 3 });
});

test("a loop shorter than a frame is drawn out to one, and B stays inside the track", async () => {
  await open();
  at(30);
  run("setLoopStart");
  run("setLoopEnd");
  run("toggleLoop");
  const range = lastLoop() as { startSeconds: number; endSeconds: number };
  expect(range.startSeconds).toBe(1);
  // At least one frame, in whole samples: the engine refuses less.
  expect((range.endSeconds - range.startSeconds) * RATE).toBeGreaterThanOrEqual(PER_FRAME);
  const length = trackLength(loaded());
  const end = (length?.frames ?? 0) / (length?.sampleRate ?? 1);
  act(() => runOscCommand({ command: "abloopSet", startSeconds: 1, endSeconds: end + 50 }, reach));
  expect((lastLoop() as { endSeconds: number }).endSeconds).toBeLessThanOrEqual(end);
});

test("a loop with only A set runs to the end of the track; with none, over the whole track", async () => {
  await open();
  const length = trackLength(loaded());
  const end = (length?.frames ?? 0) / (length?.sampleRate ?? 1);
  run("toggleLoop");
  expect(lastLoop()).toEqual({ trackId: loaded(), startSeconds: 0, endSeconds: end });
  at(60);
  run("setLoopStart");
  expect(lastLoop()).toEqual({ trackId: loaded(), startSeconds: 2, endSeconds: end });
});

test("Show Mode turns the loop off and locks its keys and OSC", async () => {
  await open();
  run("toggleLoop");
  expect(loopFor(loaded()).on).toBe(true);
  await act(() => setShowMode(true));
  expect(loopFor(loaded()).on).toBe(false);
  expect(lastLoop()).toBeNull();
  run("toggleLoop");
  at(30);
  run("setLoopStart");
  act(() => runOscCommand({ command: "abloop" }, reach));
  act(() => runOscCommand({ command: "abloopSet", startSeconds: 1, endSeconds: 2 }, reach));
  expect(loopFor(loaded())).toEqual({ a: null, b: null, on: false });
  expect(lastLoop()).toBeNull();
});

test("a chase turns the loop off, its keys do nothing, and it stays off after", async () => {
  await open();
  run("toggleLoop");
  act(() => shell.setDriver("chase"));
  expect(loopFor(loaded()).on).toBe(false);
  expect(lastLoop()).toBeNull();
  run("toggleLoop");
  expect(loopFor(loaded()).on).toBe(false);
  act(() => shell.setDriver("app"));
  expect(loopFor(loaded()).on).toBe(false);
  expect(lastLoop()).toBeNull();
});

test("another track sends its own loop, or none", async () => {
  const doc = await open(2);
  const [first, second] = doc.tracks.map((track) => track.id) as [string, string];
  at(30);
  run("setLoopStart");
  run("toggleLoop");
  const mine = lastLoop();
  act(() => {
    shell.transport.load({
      id: second,
      sampleRate: RATE,
      frames: 2880000,
      preRollSamples: 0,
      mediaPath: null,
      frameRate: "30",
      offsetFrames: 0,
      ltcChannels: [],
      mainGainDb: 0,
      aux: [null, null],
    });
  });
  expect(lastLoop()).toBeNull();
  expect(loopFor(first).on).toBe(true);
  act(() => {
    shell.transport.load({
      id: first,
      sampleRate: RATE,
      frames: 2880000,
      preRollSamples: 0,
      mediaPath: null,
      frameRate: "30",
      offsetFrames: 0,
      ltcChannels: [],
      mainGainDb: 0,
      aux: [null, null],
    });
  });
  expect(lastLoop()).toEqual(mine);
  // Kept for the session only: the document has no loop in it.
  expect(JSON.stringify(useDocument.getState().document)).not.toContain("loop");
});

test("OSC toggles the loop, turns it on or off, and sets A and B", async () => {
  await open();
  const osc = (command: Parameters<typeof runOscCommand>[0]) =>
    act(() => runOscCommand(command, reach));
  osc({ command: "abloop" });
  expect(loopFor(loaded()).on).toBe(true);
  osc({ command: "abloop", on: true });
  expect(loopFor(loaded()).on).toBe(true);
  osc({ command: "abloop", on: false });
  expect(loopFor(loaded()).on).toBe(false);
  osc({ command: "abloopSet", startSeconds: 4, endSeconds: 2 });
  expect(loopFor(loaded())).toEqual({ a: 2, b: 4, on: true });
  expect(lastLoop()).toEqual({ trackId: loaded(), startSeconds: 2, endSeconds: 4 });
});

test("the loop the engine says it plays is kept for the ruler", async () => {
  await open();
  act(() =>
    backend.audio.emitTransport({
      trackId: loaded(),
      loop: { startSeconds: 1, endSeconds: 2.5 },
    }),
  );
  expect(useLoops.getState().heard).toEqual({
    trackId: loaded(),
    startSeconds: 1,
    endSeconds: 2.5,
  });
  act(() => backend.audio.emitTransport({ trackId: loaded(), loop: null }));
  expect(useLoops.getState().heard).toBeNull();
});

test(". goes to the end, and the loop keys are [ ] and \\ by default", async () => {
  await open();
  run("toTrackEnd");
  expect(shell.transport.getState().positionSamples).toBe(2880000);
  const keymap = effectiveKeymap({});
  const key = (key: string) => matchAction(new KeyboardEvent("keydown", { key }), keymap, false);
  expect(key(".")).toBe("toTrackEnd");
  expect(key("[")).toBe("setLoopStart");
  expect(key("]")).toBe("setLoopEnd");
  expect(key("\\")).toBe("toggleLoop");
});

test("a loop the engine refuses is sent again a moment later, and a new one at once", async () => {
  await open();
  const error = vi.spyOn(console, "error").mockImplementation(() => {});
  vi.useFakeTimers();
  try {
    vi.mocked(backend.audio.setLoop).mockRejectedValueOnce({ code: "invalid", message: "no" });
    run("toggleLoop");
    await act(() => vi.advanceTimersByTimeAsync(0));
    const range = lastLoop();
    expect(loops()).toHaveLength(1);
    expect(error).toHaveBeenCalled();
    // Not again on every change of the transport, but once the moment has passed.
    at(10);
    expect(loops()).toHaveLength(1);
    await act(() => vi.advanceTimersByTimeAsync(1000));
    expect(loops()).toEqual([range, range]);
    // The off is refused, then the loop is turned on again: it goes out without waiting.
    vi.mocked(backend.audio.setLoop).mockRejectedValueOnce({ code: "invalid", message: "no" });
    at(20);
    run("toggleLoop");
    await act(() => vi.advanceTimersByTimeAsync(0));
    run("toggleLoop");
    expect(loops()).toEqual([range, range, null, range]);
  } finally {
    vi.useRealTimers();
    error.mockRestore();
  }
});

test("a loop waits for the track's length and is sent once the media is read again", async () => {
  const doc = await open();
  const path = doc.tracks[0]?.media.main?.absolutePath ?? "";
  run("toggleLoop");
  const range = lastLoop();
  expect(range).not.toBeNull();
  act(() => forgetMedia(path));
  expect(lastLoop()).toBeNull();
  at(10);
  const media = renderHook(() => useTrackMedia(loaded()));
  await waitFor(() => expect(media.result.current.status).toBe("ready"));
  media.unmount();
  expect(lastLoop()).toEqual(range);
});

// The engine's own fitting: each end rounded up to its rate, then at least one frame there.
function engineTakes(
  span: { start: number; end: number },
  trackRate: number,
  deviceRate: number,
  rate: FrameRate,
) {
  const engine = (seconds: number) =>
    Math.ceil((Math.round(seconds * trackRate) * deviceRate) / trackRate);
  const [num, den] = rate === "29.97" ? [30000, 1001] : [Number(rate), 1];
  return (engine(span.end) - engine(span.start)) * num >= deviceRate * den;
}

test("the shortest loop is one the engine takes, whatever the device's rate", () => {
  const failures: string[] = [];
  for (const trackRate of [8000, 44100, 48000, 96000, 192000, 384000]) {
    for (const deviceRate of [8000, 22050, 44100, 48000, 96000, 192000]) {
      for (const frameRate of ["24", "25", "29.97", "30"] as const) {
        for (const at of [0, 1, 7, 12345, 99999]) {
          const a = (at * 37) / trackRate;
          const span = fitLoop(
            { a, b: a, on: true },
            { sampleRate: trackRate, frames: trackRate * 60, frameRate },
          );
          if (!span || !engineTakes(span, trackRate, deviceRate, frameRate)) {
            failures.push(`${trackRate} on ${deviceRate} at ${frameRate}, sample ${at * 37}`);
          }
        }
      }
    }
  }
  expect(failures).toEqual([]);
});

test("/abloop/set with both points at or past the end of the track is ignored", async () => {
  await open();
  const length = trackLength(loaded());
  const end = (length?.frames ?? 0) / (length?.sampleRate ?? 1);
  const before = loops().length;
  for (const [startSeconds, endSeconds] of [
    [end, end + 5],
    [end + 9, end + 2],
  ]) {
    act(() => runOscCommand({ command: "abloopSet", startSeconds, endSeconds }, reach));
  }
  expect(loopFor(loaded())).toEqual({ a: null, b: null, on: false });
  expect(loops().length).toBe(before);
  act(() => runOscCommand({ command: "abloopSet", startSeconds: end + 5, endSeconds: 1 }, reach));
  expect(loopFor(loaded())).toEqual({ a: 1, b: end + 5, on: true });
});

test("a loop the engine drops on its own is sent again, at most once a second", async () => {
  await open();
  vi.useFakeTimers();
  try {
    run("toggleLoop");
    const range = lastLoop() as { startSeconds: number; endSeconds: number };
    const plays = { startSeconds: range.startSeconds, endSeconds: range.endSeconds };
    const heard = (loop: typeof plays | null) =>
      act(() => backend.audio.emitTransport({ trackId: loaded(), loop }));
    // The engine forgets the loop when it goes on to the same track at its end.
    heard(plays);
    heard(null);
    expect(loops()).toEqual([range, range]);
    // Still not heard: the engine did not take it, and nothing more goes out.
    heard(null);
    expect(loops()).toHaveLength(2);
    heard(plays);
    heard(null);
    at(10);
    expect(loops()).toHaveLength(2);
    await act(() => vi.advanceTimersByTimeAsync(1000));
    expect(loops()).toEqual([range, range, range]);
  } finally {
    vi.useRealTimers();
  }
});

// Turns the loop on, then has the engine drop it twice, the second time within a second.
async function droppedTwice() {
  run("toggleLoop");
  const range = lastLoop() as { startSeconds: number; endSeconds: number };
  const plays = { startSeconds: range.startSeconds, endSeconds: range.endSeconds };
  const heard = (loop: typeof plays | null, trackId = loaded()) =>
    act(() => backend.audio.emitTransport({ trackId, loop }));
  heard(plays);
  heard(null);
  heard(plays);
  heard(null);
  return { range, plays, heard };
}

test("a loop the engine puts back by itself while the app wants none is turned off", async () => {
  await open();
  vi.useFakeTimers();
  try {
    const { range, plays, heard } = await droppedTwice();
    expect(loops()).toEqual([range, range]);
    // Turned off while the engine has none: nothing to send.
    run("toggleLoop");
    expect(loops()).toHaveLength(2);
    // The engine plays it again on its own, and is told not to.
    heard(plays);
    expect(loops()).toEqual([range, range, null]);
    await act(() => vi.advanceTimersByTimeAsync(1000));
    expect(loops()).toHaveLength(3);
    expect(vi.getTimerCount()).toBe(0);
  } finally {
    vi.useRealTimers();
  }
});

test("a loop dropped again before the engine answered, then refused, is asked again", async () => {
  await open();
  const error = vi.spyOn(console, "error").mockImplementation(() => {});
  vi.useFakeTimers();
  try {
    let answer = () => {};
    run("toggleLoop");
    const range = lastLoop() as { startSeconds: number; endSeconds: number };
    const plays = { startSeconds: range.startSeconds, endSeconds: range.endSeconds };
    const heard = (loop: typeof plays | null) =>
      act(() => backend.audio.emitTransport({ trackId: loaded(), loop }));
    vi.mocked(backend.audio.setLoop).mockImplementationOnce(
      () => new Promise<void>((resolve) => (answer = resolve)),
    );
    heard(plays);
    heard(null);
    expect(loops()).toEqual([range, range]);
    // Dropped again before the engine answered the second send.
    heard(plays);
    heard(null);
    await act(async () => answer());
    vi.mocked(backend.audio.setLoop).mockRejectedValueOnce({ code: "invalid", message: "no" });
    await act(() => vi.advanceTimersByTimeAsync(1000));
    expect(loops()).toEqual([range, range, range]);
    // Refused: the engine has no loop, so it is asked again.
    await act(() => vi.advanceTimersByTimeAsync(1000));
    expect(loops()).toEqual([range, range, range, range]);
  } finally {
    vi.useRealTimers();
    error.mockRestore();
  }
});

test("a loop that ends on another track is not sent again", async () => {
  await open();
  vi.useFakeTimers();
  try {
    run("toggleLoop");
    const range = lastLoop() as { startSeconds: number; endSeconds: number };
    const plays = { startSeconds: range.startSeconds, endSeconds: range.endSeconds };
    act(() => backend.audio.emitTransport({ trackId: loaded(), loop: plays }));
    act(() => backend.audio.emitTransport({ trackId: "another", loop: null }));
    await act(() => vi.advanceTimersByTimeAsync(1000));
    expect(loops()).toEqual([range]);
  } finally {
    vi.useRealTimers();
  }
});

test("a loop cleared while it waits to be sent again sends nothing and leaves no timer", async () => {
  await open();
  vi.useFakeTimers();
  try {
    const { range } = await droppedTwice();
    // The toggle also sends the OSC loop state, held back a while, unless a hold from open() on
    // the real clock still runs: past it, the loop's own timer is all that is left either way.
    vi.advanceTimersByTime(LOOP_STATE_EVERY_MS);
    expect(vi.getTimerCount()).toBe(1);
    run("toggleLoop");
    await act(() => vi.advanceTimersByTimeAsync(1000));
    expect(loops()).toEqual([range, range]);
    expect(vi.getTimerCount()).toBe(0);
  } finally {
    vi.useRealTimers();
  }
});

test("a refusal that comes after the loops are stopped sets no timer", async () => {
  await open();
  const error = vi.spyOn(console, "error").mockImplementation(() => {});
  vi.useFakeTimers();
  try {
    const audio = new MemoryAudio();
    let refuse = (_reason: unknown) => {};
    const setLoop = vi
      .spyOn(audio, "setLoop")
      .mockImplementation(() => new Promise<void>((_resolve, reject) => (refuse = reject)));
    const stop = initLoops(shell.transport, audio);
    run("toggleLoop");
    expect(setLoop).toHaveBeenCalledTimes(1);
    stop();
    // Not 0: initLoopState's OSC hold from open() may still run, as the test runs fast or slow.
    const before = vi.getTimerCount();
    await act(async () => refuse({ code: "invalid", message: "no" }));
    expect(vi.getTimerCount()).toBe(before);
    await act(() => vi.advanceTimersByTimeAsync(1000));
    expect(setLoop).toHaveBeenCalledTimes(1);
  } finally {
    vi.useRealTimers();
    error.mockRestore();
  }
});

test("after a refusal the loop turned off goes out, whichever send the engine took last", async () => {
  await open();
  const error = vi.spyOn(console, "error").mockImplementation(() => {});
  vi.useFakeTimers();
  try {
    let take = () => {};
    let refuse = (_reason: unknown) => {};
    vi.mocked(backend.audio.setLoop)
      .mockImplementationOnce(() => new Promise<void>((resolve) => (take = resolve)))
      .mockImplementationOnce(() => new Promise<void>((_resolve, reject) => (refuse = reject)));
    run("toggleLoop");
    at(30);
    run("setLoopStart");
    expect(loops()).toHaveLength(2);
    // The engine takes the first and refuses the second: it plays the first.
    await act(async () => take());
    await act(async () => refuse({ code: "invalid", message: "no" }));
    run("toggleLoop");
    expect(lastLoop()).toBeNull();
  } finally {
    vi.useRealTimers();
    error.mockRestore();
  }
});

test("a refused loop the engine then drops still waits its second", async () => {
  await open();
  const error = vi.spyOn(console, "error").mockImplementation(() => {});
  vi.useFakeTimers();
  try {
    vi.mocked(backend.audio.setLoop).mockRejectedValueOnce({ code: "invalid", message: "no" });
    run("toggleLoop");
    await act(() => vi.advanceTimersByTimeAsync(0));
    const range = lastLoop() as { startSeconds: number; endSeconds: number };
    const plays = { startSeconds: range.startSeconds, endSeconds: range.endSeconds };
    // An older loop the engine still played ends on the same track.
    act(() => backend.audio.emitTransport({ trackId: loaded(), loop: plays }));
    act(() => backend.audio.emitTransport({ trackId: loaded(), loop: null }));
    at(10);
    expect(loops()).toEqual([range]);
    await act(() => vi.advanceTimersByTimeAsync(1000));
    expect(loops()).toEqual([range, range]);
  } finally {
    vi.useRealTimers();
    error.mockRestore();
  }
});
