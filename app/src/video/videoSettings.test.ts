import { invoke } from "@tauri-apps/api/core";
import { expect, test, vi } from "vitest";
import { DEFAULT_SETTINGS, DEFAULT_VIDEO_SETTINGS, normalizeVideoSettings } from "../backend/port";
import { TauriBackend } from "../backend/tauri";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(), Channel: class {} }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(async () => () => {}) }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: vi.fn() }));
vi.mock("@tauri-apps/api/webview", () => ({ getCurrentWebview: () => ({}) }));
vi.mock("@tauri-apps/api/window", () => ({ getCurrentWindow: () => ({}) }));

test("the defaults are the ones of the plan", () => {
  expect(DEFAULT_VIDEO_SETTINGS).toEqual({
    notesOverlay: {
      enabled: false,
      fontSize: 48,
      fit: true,
      align: "bottom",
      color: "cueType",
      showCueId: true,
      background: "#000000B3",
    },
    windowOverlay: { timecode: true, countdown: true, logo: true },
    window: { monitor: null, x: null, y: null, width: 960, height: 540, fullscreen: false },
  });
  expect(DEFAULT_SETTINGS.video).toEqual(DEFAULT_VIDEO_SETTINGS);
});

test("a missing or broken section reads as the defaults", () => {
  for (const raw of [undefined, null, 5, "video", [1, 2]]) {
    expect(normalizeVideoSettings(raw)).toEqual(DEFAULT_VIDEO_SETTINGS);
  }
});

test("each bad field goes back to its own default and the good ones stay", () => {
  const read = normalizeVideoSettings({
    notesOverlay: {
      enabled: true,
      fontSize: "big",
      fit: false,
      align: "left",
      color: "white",
      showCueId: 1,
      background: "red",
    },
    windowOverlay: { timecode: "no", countdown: false, logo: "off" },
    window: { monitor: 3, x: 40, y: "top", width: 0, height: -5, fullscreen: true },
  });
  expect(read).toEqual({
    notesOverlay: {
      enabled: true,
      fontSize: 48,
      fit: false,
      align: "bottom",
      color: "white",
      showCueId: true,
      background: "#000000B3",
    },
    windowOverlay: { timecode: true, countdown: false, logo: true },
    window: { monitor: null, x: 40, y: null, width: 960, height: 540, fullscreen: true },
  });
});

test("the font size is held in 12 to 200; a number that is not whole is the default", () => {
  const size = (fontSize: unknown) =>
    normalizeVideoSettings({ notesOverlay: { fontSize } }).notesOverlay.fontSize;
  expect(size(4)).toBe(12);
  expect(size(-3)).toBe(12);
  expect(size(900)).toBe(200);
  expect(size(64)).toBe(64);
  expect(size(64.6)).toBe(48);
  expect(size(Number.NaN)).toBe(48);
});

test("a background takes #RRGGBB and #RRGGBBAA only", () => {
  const background = (value: unknown) =>
    normalizeVideoSettings({ notesOverlay: { background: value } }).notesOverlay.background;
  expect(background("#aabbcc")).toBe("#aabbcc");
  expect(background("#AABBCC80")).toBe("#AABBCC80");
  for (const bad of ["#abc", "#AABBCCD", "AABBCC", "#GGHHII", 5]) {
    expect(background(bad)).toBe("#000000B3");
  }
});

test("a shell that knows no video section gets the defaults, a damaged one is repaired", async () => {
  const backend = new TauriBackend();
  const { video: _video, ...old } = structuredClone(DEFAULT_SETTINGS);
  vi.mocked(invoke).mockResolvedValueOnce(old);
  expect((await backend.loadSettings()).video).toEqual(DEFAULT_VIDEO_SETTINGS);

  const damaged = structuredClone(DEFAULT_SETTINGS) as unknown as Record<string, unknown>;
  damaged.video = { notesOverlay: { fontSize: 300, align: "top" } };
  vi.mocked(invoke).mockResolvedValueOnce(damaged);
  const loaded = await backend.loadSettings();
  expect(loaded.video.notesOverlay.fontSize).toBe(200);
  expect(loaded.video.notesOverlay.align).toBe("top");
  expect(loaded.video.windowOverlay).toEqual(DEFAULT_VIDEO_SETTINGS.windowOverlay);
});
