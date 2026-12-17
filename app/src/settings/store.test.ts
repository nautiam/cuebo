import { beforeEach, expect, test } from "vitest";
import { MemoryBackend } from "../backend/memory";
import { DEFAULT_SETTINGS, type Settings } from "../backend/port";
import { endOfTrackFor } from "../document/nextTrack";
import { sampleProject } from "../test/app";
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

// Sections whose shell side is on another branch (plan 10 task 5, plan 11 task 4): the fixture
// has them once that merges. Until then the rest is compared; afterwards the whole is, so empty
// this list then.
const NOT_IN_FIXTURE_YET = ["timecodeIn", "osc"];

test("the TypeScript defaults match the shared fixture", () => {
  const fixture = JSON.parse(readFixture("settings-default.json"));
  const wanted = structuredClone(
    Object.fromEntries(
      Object.entries(DEFAULT_SETTINGS).filter(
        ([key]) => !NOT_IN_FIXTURE_YET.includes(key) || key in fixture,
      ),
    ),
  ) as typeof DEFAULT_SETTINGS;
  // The columns OSC and COMMAND come with the shell side of plan 11; empty this when they do.
  const fixtureColumns: { id: string }[] = fixture.cues.columns;
  wanted.cues.columns = wanted.cues.columns.filter(
    (column) =>
      !["osc", "command"].includes(column.id) || fixtureColumns.some((c) => c.id === column.id),
  );
  expect(wanted).toEqual(fixture);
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

test("a settings file without endOfTrack reads as stop", async () => {
  // What the settings of plan 5 hand over: no tracks.endOfTrack yet.
  const plan5 = JSON.parse(readFixture("settings-plan5.json")) as Settings;
  expect("endOfTrack" in plan5.tracks).toBe(false);
  const backend = new MemoryBackend();
  await backend.saveSettings(plan5);
  await initSettings(backend);
  const { settings } = useSettings.getState();
  const track = sampleProject(["/a.wav"]).tracks[0];
  if (!track) throw new Error("no track");
  expect(endOfTrackFor(track, settings)).toBe("stop");
  // The rest of the file is kept as it was.
  expect(settings.tracks.numbering).toBe("numberOnly");
  expect(settings.audioOutput.volumeDb).toBe(-6.5);
  expect(settings.timecode.artnet.address).toBe("10.0.0.20");
  // A later change to the section writes the field.
  await updateSection("tracks", { endOfTrack: "advance" });
  expect((await backend.loadSettings()).tracks).toEqual({
    numbering: "numberOnly",
    skipToStartOnChange: false,
    endOfTrack: "advance",
  });
});
