import { expect, test } from "vitest";
import { MemoryBackend } from "./memory";
import {
  type BackendErrorCode,
  DEFAULT_SETTINGS,
  errorDetail,
  joinPath,
  normalizeCacheCapGb,
  normalizeLtcSlots,
} from "./port";

test("joinPath follows the folder's separator", () => {
  expect(joinPath("C:\\out", "a.csv")).toBe("C:\\out\\a.csv");
  expect(joinPath("C:\\out\\", "a.csv")).toBe("C:\\out\\a.csv");
  expect(joinPath("/out", "a.csv")).toBe("/out/a.csv");
  expect(joinPath("/out/", "a.csv")).toBe("/out/a.csv");
});

test.each<[BackendErrorCode, boolean]>([
  ["io", true],
  ["invalid", true],
  ["decode", true],
  ["unsupportedMedia", true],
  ["notAProject", false],
  ["newerVersion", false],
  ["notATemplate", false],
  ["tooLarge", false],
  ["notText", false],
  ["invalidName", false],
  ["exists", false],
  ["cancelled", false],
  ["noAudio", false],
  ["unreachable", true],
  ["notLive", false],
  ["noReply", false],
])("errorDetail for %s keeps the backend message: %s", (code, kept) => {
  expect(errorDetail({ code, message: "raw text" })).toBe(kept ? "raw text" : "");
});

test("errorDetail trims the message and gives nothing for a blank one", () => {
  expect(errorDetail({ code: "io", message: "  denied \n" })).toBe("denied");
  expect(errorDetail({ code: "io", message: "  \n" })).toBe("");
});

test("has defaults for the audio output and timecode sections", () => {
  expect(DEFAULT_SETTINGS.audioOutput).toEqual({
    device: null,
    routes: {},
    volumeDb: 0,
    ltcSlots: [OFF, OFF],
    cacheCapGb: 20,
  });
  expect(DEFAULT_SETTINGS.timecode).toEqual({
    ltc: { levelDb: -18, muted: false },
    mtc: { enabled: false, port: null, offsetFrames: 0 },
    artnet: { enabled: false, interface: null, mode: "broadcast", address: "", offsetFrames: 0 },
  });
});

test("the memory backend starts with the audio output and timecode defaults", async () => {
  const settings = await new MemoryBackend().loadSettings();
  expect(settings.audioOutput).toEqual(DEFAULT_SETTINGS.audioOutput);
  expect(settings.timecode).toEqual(DEFAULT_SETTINGS.timecode);
});

const OFF = { enabled: false, device: null, delayMs: 0, music: false };

test("the LTC slots are two slots that are off at first", () => {
  expect(DEFAULT_SETTINGS.audioOutput.ltcSlots).toEqual([OFF, OFF]);
  // Two separate objects: changing one must not change the other.
  expect(DEFAULT_SETTINGS.audioOutput.ltcSlots[0]).not.toBe(
    DEFAULT_SETTINGS.audioOutput.ltcSlots[1],
  );
});

test("settings from before the LTC slots get two slots that are off", () => {
  expect(normalizeLtcSlots(undefined)).toEqual([OFF, OFF]);
  expect(normalizeLtcSlots(null)).toEqual([OFF, OFF]);
  expect(normalizeLtcSlots("slots")).toEqual([OFF, OFF]);
  expect(normalizeLtcSlots([])).toEqual([OFF, OFF]);
});

test("there are always two slots: one is filled in, a third is cut", () => {
  const first = { enabled: true, device: "Scarlett", delayMs: 12, music: false };
  expect(normalizeLtcSlots([first])).toEqual([first, OFF]);
  expect(normalizeLtcSlots([first, { ...first, device: "Second" }, first])).toEqual([
    first,
    { ...first, device: "Second" },
  ]);
});

test("a slot keeps the id of its device, and has none without a device", () => {
  const first = { enabled: true, device: "USB", deviceId: "alsa:id1", delayMs: 0, music: false };
  const read = normalizeLtcSlots([first, { ...OFF, deviceId: "alsa:id2" }]);
  expect(read[0]).toStrictEqual(first);
  expect(read[1]).toStrictEqual(OFF);
  expect(normalizeLtcSlots([{ ...first, deviceId: 7 }])[0]).toStrictEqual({
    enabled: true,
    device: "USB",
    delayMs: 0,
    music: false,
  });
});

test("two slots under one label clash by id when both have one", () => {
  const first = { enabled: true, device: "USB", deviceId: "alsa:id1", delayMs: 0, music: false };
  const twin = { ...first, deviceId: "alsa:id2" };
  expect(normalizeLtcSlots([first, twin])).toEqual([first, twin]);
  expect(normalizeLtcSlots([first, first])).toEqual([first, { ...first, enabled: false }]);
  const label = { enabled: true, device: "USB", delayMs: 0, music: false };
  expect(normalizeLtcSlots([first, label])).toEqual([first, { ...label, enabled: false }]);
});

test("two slots on one device: the later is turned off, keeping its device and delay", () => {
  const first = { enabled: true, device: "X", delayMs: 12, music: false };
  const later = { enabled: true, device: "X", delayMs: -4, music: false };
  expect(normalizeLtcSlots([first, later])).toEqual([first, { ...later, enabled: false }]);
  // Only two that are both on clash, as the shell reads them.
  const off = { ...first, enabled: false };
  expect(normalizeLtcSlots([off, later])).toEqual([off, later]);
  const other = { enabled: true, device: "Y", delayMs: 0, music: false };
  expect(normalizeLtcSlots([first, other])).toEqual([first, other]);
});

test.each([
  ["enabled", "yes", { ...OFF, device: "A", delayMs: 5, music: false }],
  ["enabled", 1, { ...OFF, device: "A", delayMs: 5, music: false }],
  ["device", 7, { enabled: true, device: null, delayMs: 5, music: false }],
  ["device", "  ", { enabled: true, device: null, delayMs: 5, music: false }],
  ["device", null, { enabled: true, device: null, delayMs: 5, music: false }],
  ["delayMs", 251, { enabled: true, device: "A", delayMs: 0, music: false }],
  ["delayMs", -251, { enabled: true, device: "A", delayMs: 0, music: false }],
  ["delayMs", 1.5, { enabled: true, device: "A", delayMs: 0, music: false }],
  ["delayMs", "5", { enabled: true, device: "A", delayMs: 0, music: false }],
  ["delayMs", Number.NaN, { enabled: true, device: "A", delayMs: 0, music: false }],
  ["delayMs", 250, { enabled: true, device: "A", delayMs: 250, music: false }],
  ["delayMs", -250, { enabled: true, device: "A", delayMs: -250, music: false }],
  ["music", "yes", { enabled: true, device: "A", delayMs: 5, music: false }],
  ["music", 1, { enabled: true, device: "A", delayMs: 5, music: false }],
  ["music", true, { enabled: true, device: "A", delayMs: 5, music: true }],
])("a bad %s (%j) costs only that field of that slot", (field, value, expected) => {
  const slot = { enabled: true, device: "A", delayMs: 5, [field]: value };
  const other = { enabled: true, device: "B", delayMs: -3, music: false };
  expect(normalizeLtcSlots([slot, other])).toEqual([expected, other]);
});

test("a slot that is not an object goes back to its own default only", () => {
  const second = { enabled: true, device: "B", delayMs: 9, music: false };
  expect(normalizeLtcSlots([5, second])).toEqual([OFF, second]);
  expect(normalizeLtcSlots([null, second])).toEqual([OFF, second]);
});

test.each([
  [20, 20],
  [1, 1],
  [1024, 1024],
  [2.5, 2.5],
  [0, 20],
  [0.5, 20],
  [1025, 20],
  [-3, 20],
  [Number.NaN, 20],
  [Number.POSITIVE_INFINITY, 20],
  ["30", 20],
  [null, 20],
  [undefined, 20],
])("a cache cap of %s GB is read as %s", (value, read) => {
  expect(normalizeCacheCapGb(value)).toBe(read);
});

test("a slot saved before music could play there does not play it", () => {
  expect(normalizeLtcSlots([{ enabled: true, device: "A", delayMs: 5 }])).toEqual([
    { enabled: true, device: "A", delayMs: 5, music: false },
    OFF,
  ]);
});
