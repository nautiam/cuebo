import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { DEFAULT_SETTINGS } from "../backend/port";
import { useSettings } from "../settings/store";
import {
  adjustVolumeFromOsc,
  currentVolumeDb,
  formatVolumeDb,
  oscFromVolume,
  SAVE_VOLUME_AFTER_MS,
  saveVolume,
  setVolumeFromOsc,
  useLiveVolume,
  volumeFromOsc,
} from "./volume";

const setLevels = vi.fn();
const backend = { audio: { setLevels } } as unknown as Parameters<typeof setVolumeFromOsc>[1];
const saved = () => useSettings.getState().settings.audioOutput.volumeDb;
const heard = () => setLevels.mock.calls.at(-1)?.[0].volumeDb;

beforeEach(() => {
  vi.useFakeTimers();
  setLevels.mockClear();
  useLiveVolume.setState({ db: null });
  useSettings.setState({ settings: structuredClone(DEFAULT_SETTINGS) });
});

afterEach(() => {
  vi.useRealTimers();
});

test("0–255 is even steps of dB, as the table of the plan has it", () => {
  const table: [number, string][] = [
    [255, "0"],
    [230, "-5.9"],
    [191, "-15.1"],
    [128, "-29.9"],
    [64, "-44.9"],
    [16, "-56.2"],
    [1, "-59.8"],
    [0, "-60"],
  ];
  for (const [value, db] of table) expect(formatVolumeDb(volumeFromOsc(value))).toBe(db);
  expect(volumeFromOsc(255)).toBe(0);
  expect(volumeFromOsc(0)).toBe(-60);
  expect(volumeFromOsc(400)).toBe(0);
  expect(volumeFromOsc(-3)).toBe(-60);
});

test("every value comes back out as it went in", () => {
  for (let value = 0; value <= 255; value += 1) {
    expect(oscFromVolume(volumeFromOsc(value))).toBe(value);
  }
  expect(oscFromVolume(-6)).toBe(230);
  expect(oscFromVolume(5)).toBe(255);
  expect(oscFromVolume(-90)).toBe(0);
});

test("adjust +1 from off reaches 0 dB in 255 steps and -1 comes back, never sticking", () => {
  setVolumeFromOsc(0, backend);
  let steps = 0;
  let last = currentVolumeDb();
  while (currentVolumeDb() < 0) {
    adjustVolumeFromOsc(1, backend);
    steps += 1;
    expect(currentVolumeDb()).toBeGreaterThan(last);
    last = currentVolumeDb();
    expect(steps).toBeLessThanOrEqual(255);
  }
  expect(steps).toBe(255);
  expect(currentVolumeDb()).toBe(0);
  for (let n = 0; n < 255; n += 1) adjustVolumeFromOsc(-1, backend);
  expect(currentVolumeDb()).toBe(-60);
  adjustVolumeFromOsc(-1, backend);
  expect(currentVolumeDb()).toBe(-60);
});

test("a half step twice is one step, from a level the slider set too", () => {
  useSettings.setState({
    settings: {
      ...DEFAULT_SETTINGS,
      audioOutput: { ...DEFAULT_SETTINGS.audioOutput, volumeDb: -6 },
    },
  });
  adjustVolumeFromOsc(0.5, backend);
  adjustVolumeFromOsc(0.5, backend);
  expect(oscFromVolume(currentVolumeDb())).toBe(231);
  adjustVolumeFromOsc(-1, backend);
  expect(currentVolumeDb()).toBeCloseTo(-6, 9);
});

test("the engine hears it at once, and the file is written 500 ms after the last one", () => {
  setVolumeFromOsc(128, backend);
  expect(heard()).toBeCloseTo(-29.88, 2);
  expect(saved()).toBe(0);
  vi.advanceTimersByTime(SAVE_VOLUME_AFTER_MS - 1);
  setVolumeFromOsc(64, backend);
  vi.advanceTimersByTime(SAVE_VOLUME_AFTER_MS - 1);
  expect(saved()).toBe(0);
  vi.advanceTimersByTime(1);
  expect(saved()).toBe(heard());
  expect(saved()).toBeCloseTo(-44.94, 2);
  expect(useLiveVolume.getState().db).toBeNull();
});

test("the engine keeps the LTC level and mute the settings have", () => {
  useSettings.setState({
    settings: {
      ...DEFAULT_SETTINGS,
      timecode: {
        ...DEFAULT_SETTINGS.timecode,
        ltc: { ...DEFAULT_SETTINGS.timecode.ltc, levelDb: -12, muted: true },
      },
    },
  });
  setVolumeFromOsc(255, backend);
  expect(setLevels).toHaveBeenLastCalledWith({ volumeDb: 0, ltcLevelDb: -12, ltcMuted: true });
});

test("a level the file already has is not written again", () => {
  setVolumeFromOsc(255, backend);
  const before = useSettings.getState().settings;
  saveVolume();
  expect(useSettings.getState().settings).toBe(before);
});

test("the label shows a whole dB as before and a fraction with one decimal", () => {
  expect(formatVolumeDb(-6)).toBe("-6");
  expect(formatVolumeDb(-29.882352941)).toBe("-29.9");
  expect(formatVolumeDb(-0.04)).toBe("0");
  expect(formatVolumeDb(-5.96)).toBe("-6");
});
