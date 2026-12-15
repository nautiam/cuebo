import { expect, test } from "vitest";
import { DEFAULT_CUE_TYPES, newProject, TRACK_COLORS } from "./defaults";

test("a new project has the seven default cue types in order and nothing else", () => {
  let n = 0;
  const doc = newProject(() => `id-${++n}`);
  expect(doc.tracks).toEqual([]);
  expect(doc.cues).toEqual([]);
  expect(doc.cueTypes.map((t) => t.name)).toEqual([
    "Lighting",
    "Sound",
    "Video",
    "Pyro",
    "Choreo",
    "Notes",
    "Standby",
  ]);
  expect(doc.cueTypes.map((t) => t.color)).toEqual(DEFAULT_CUE_TYPES.map((t) => t.color));
  expect(new Set(doc.cueTypes.map((t) => t.id)).size).toBe(7);
  expect(doc.cueTypes.every((t) => !t.hidden && !t.locked)).toBe(true);
});

test("colours are #RRGGBB", () => {
  for (const color of [...TRACK_COLORS, ...DEFAULT_CUE_TYPES.map((t) => t.color)]) {
    expect(color).toMatch(/^#[0-9A-F]{6}$/);
  }
  expect(TRACK_COLORS.length).toBe(8);
});
