import { expect, test } from "vitest";
import { MemoryBackend } from "./memory";
import { type BackendErrorCode, DEFAULT_SETTINGS, errorDetail, joinPath } from "./port";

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
])("errorDetail for %s keeps the backend message: %s", (code, kept) => {
  expect(errorDetail({ code, message: "raw text" })).toBe(kept ? "raw text" : "");
});

test("errorDetail trims the message and gives nothing for a blank one", () => {
  expect(errorDetail({ code: "io", message: "  denied \n" })).toBe("denied");
  expect(errorDetail({ code: "io", message: "  \n" })).toBe("");
});

test("has defaults for the audio output and timecode sections", () => {
  expect(DEFAULT_SETTINGS.audioOutput).toEqual({ device: null, routes: {}, volumeDb: 0 });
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
