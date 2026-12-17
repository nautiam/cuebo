import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { MemoryAudio } from "../backend/memory";
import { DEFAULT_SETTINGS, type OscStatusState } from "../backend/port";
import { useSettings } from "../settings/store";
import type { Transport, TransportState } from "../transport/port";
import { resetLiveVolume, setVolumeFromOsc } from "../transport/volume";
import { initStatus, STATUS_EVERY_MS } from "./status";

function fakeTransport() {
  let state: TransportState = {
    status: "stopped",
    trackId: "a",
    positionSamples: 0,
    sampleRate: 48000,
    engine: "audio",
    driver: "app",
  };
  const listeners = new Set<(state: TransportState) => void>();
  const transport = {
    getState: () => state,
    subscribe(listener: (state: TransportState) => void) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  } as unknown as Transport;
  const set = (patch: Partial<TransportState>) => {
    state = { ...state, ...patch };
    for (const listener of [...listeners]) listener(state);
  };
  return { transport, set };
}

let audio: MemoryAudio;
let stop: () => void = () => {};
const sent = (): OscStatusState[] => audio.statuses;
const last = () => sent().at(-1);

beforeEach(() => {
  vi.useFakeTimers();
  audio = new MemoryAudio();
  resetLiveVolume();
  useSettings.setState({ settings: structuredClone(DEFAULT_SETTINGS) });
});

afterEach(() => {
  stop();
  vi.useRealTimers();
});

test("it goes out at once: stopped, OUT at 0 dB, not chasing", () => {
  const { transport } = fakeTransport();
  stop = initStatus(transport, audio);
  expect(sent()).toEqual([{ playing: false, volume: 255, chasing: false }]);
});

test("playing started by the incoming timecode is playing too", () => {
  const { transport, set } = fakeTransport();
  stop = initStatus(transport, audio);
  vi.advanceTimersByTime(STATUS_EVERY_MS);
  set({ driver: "chase", status: "playing" });
  expect(last()).toEqual({ playing: true, volume: 255, chasing: true });
  vi.advanceTimersByTime(STATUS_EVERY_MS);
  set({ status: "paused" });
  expect(last()).toEqual({ playing: false, volume: 255, chasing: true });
  vi.advanceTimersByTime(STATUS_EVERY_MS);
  set({ driver: "app" });
  expect(last()).toEqual({ playing: false, volume: 255, chasing: false });
});

test("a fader moved fast goes out once each 100 ms, ending on its last value", () => {
  const { transport, set } = fakeTransport();
  stop = initStatus(transport, audio);
  vi.advanceTimersByTime(STATUS_EVERY_MS);
  setVolumeFromOsc(200, { audio });
  expect(sent()).toHaveLength(2);
  expect(last()?.volume).toBe(200);
  for (let value = 199; value >= 150; value -= 1) setVolumeFromOsc(value, { audio });
  vi.advanceTimersByTime(STATUS_EVERY_MS / 2);
  expect(sent()).toHaveLength(2);
  vi.advanceTimersByTime(STATUS_EVERY_MS / 2);
  expect(sent()).toHaveLength(3);
  expect(last()?.volume).toBe(150);
  // The playhead moving changes none of the three: nothing goes out.
  set({ positionSamples: 4800 });
  vi.advanceTimersByTime(STATUS_EVERY_MS * 10);
  expect(sent()).toHaveLength(3);
});

test("OUT from the slider or the settings goes out as OSC would set it", () => {
  const { transport } = fakeTransport();
  stop = initStatus(transport, audio);
  vi.advanceTimersByTime(STATUS_EVERY_MS);
  useSettings.setState({
    settings: {
      ...DEFAULT_SETTINGS,
      audioOutput: { ...DEFAULT_SETTINGS.audioOutput, volumeDb: -6 },
    },
  });
  expect(last()?.volume).toBe(230);
});

test("a status the shell refused goes out again with the next change", async () => {
  const { transport, set } = fakeTransport();
  const send = vi.spyOn(audio, "sendStatus").mockRejectedValueOnce(new Error("refused"));
  vi.spyOn(console, "error").mockImplementation(() => {});
  stop = initStatus(transport, audio);
  await vi.advanceTimersByTimeAsync(STATUS_EVERY_MS);
  set({ positionSamples: 1 });
  expect(send).toHaveBeenCalledTimes(2);
  expect(send).toHaveBeenLastCalledWith({ playing: false, volume: 255, chasing: false });
});
