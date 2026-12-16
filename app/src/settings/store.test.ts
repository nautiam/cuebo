import { beforeEach, expect, test } from "vitest";
import { MemoryBackend } from "../backend/memory";
import { DEFAULT_SETTINGS, type Settings } from "../backend/port";
import { readFixture } from "../test/fixtures";
import { initSettings, updateSection, updateSettings, useSettings } from "./store";

class SlowBackend extends MemoryBackend {
  saved: Settings[] = [];
  private release: (() => void)[] = [];

  override saveSettings(settings: Settings): Promise<void> {
    this.saved.push(structuredClone(settings));
    return new Promise((resolve) => this.release.push(resolve));
  }

  finishNext() {
    this.release.shift()?.();
  }

  get pending() {
    return this.release.length;
  }
}

async function flush() {
  for (let i = 0; i < 5; i++) await Promise.resolve();
}

beforeEach(async () => {
  await initSettings(new MemoryBackend());
});

test("the TypeScript defaults match the shared fixture", () => {
  expect(DEFAULT_SETTINGS).toEqual(JSON.parse(readFixture("settings-default.json")));
});

test("updating a section keeps the other sections", async () => {
  await updateSettings({ language: "vi" });
  await updateSection("cues", { countdown: false });
  const { settings } = useSettings.getState();
  expect(settings.cues).toEqual({ ...DEFAULT_SETTINGS.cues, countdown: false });
  expect(settings.language).toBe("vi");
  expect(settings.backup).toEqual(DEFAULT_SETTINGS.backup);
});

test("saves reach the backend in the order they were made", async () => {
  const backend = new SlowBackend();
  await initSettings(backend);
  const first = updateSettings({ returnToStartOnStop: true });
  const second = updateSection("layout", { breakdown: true });
  const third = updateSection("layout", { timelineShare: 0.5 });
  await flush();
  expect(backend.saved).toHaveLength(1);
  backend.finishNext();
  await first;
  await flush();
  expect(backend.saved).toHaveLength(2);
  expect(backend.pending).toBe(1);
  backend.finishNext();
  await Promise.all([second, third]);
  const last = backend.saved.at(-1);
  expect(last?.returnToStartOnStop).toBe(true);
  expect(last?.layout).toEqual({ breakdown: true, timelineShare: 0.5 });
  expect(backend.saved[0]?.layout).toEqual(DEFAULT_SETTINGS.layout);
});

test("updateSection merges a patch into audioOutput and timecode", async () => {
  const backend = new MemoryBackend();
  await initSettings(backend);
  await updateSection("audioOutput", { volumeDb: -12 });
  await updateSection("timecode", { ltc: { levelDb: -24, muted: true } });
  const { settings } = useSettings.getState();
  expect(settings.audioOutput).toEqual({ ...DEFAULT_SETTINGS.audioOutput, volumeDb: -12 });
  expect(settings.timecode).toEqual({
    ...DEFAULT_SETTINGS.timecode,
    ltc: { levelDb: -24, muted: true },
  });
  const saved = await backend.loadSettings();
  expect(saved.audioOutput.volumeDb).toBe(-12);
  expect(saved.timecode.ltc).toEqual({ levelDb: -24, muted: true });
  expect(saved.timecode.mtc).toEqual(DEFAULT_SETTINGS.timecode.mtc);
});
