import { expect, test } from "vitest";
import type { Cue, CueType } from "../backend/port";
import { frameDelta, markers, rangeBetween } from "./cueGeometry";
import type { View } from "./geometry";

const types: CueType[] = [
  { id: "light", name: "Lighting", color: "#F2B33D", hidden: false, locked: false },
  { id: "pyro", name: "Pyro", color: "#F2736B", hidden: false, locked: true },
];

function cue(id: string, frame: number, extra: Partial<Cue> = {}): Cue {
  return {
    id,
    trackId: "t",
    frame,
    typeId: "light",
    label: "",
    number: null,
    fadeUp: null,
    fadeDown: null,
    fadeToNext: false,
    note: "",
    ...extra,
  };
}

// 48 kHz, 30 fps: one frame is 1600 samples, 10/3 px at 480 samples per pixel.
const view: View = { startSample: 0, samplesPerPixel: 480, widthPx: 800 };

test("a marker sits at its frame's first sample", () => {
  const [marker] = markers([cue("a", 30)], types, view, 48000, "30", ["a"]);
  expect(marker).toMatchObject({ x: 100, fadeWidthPx: 0, color: "#F2B33D", selected: true });
  expect(marker?.locked).toBe(false);
  const [locked] = markers(
    [cue("p", 3, { typeId: "pyro", fadeUp: 1 })],
    types,
    view,
    48000,
    "30",
    [],
  );
  expect(locked).toMatchObject({ x: 10, fadeWidthPx: 100, locked: true, selected: false });
});

test("markers outside the view are left out, unless their fade reaches in", () => {
  const scrolled: View = { ...view, startSample: 480000 };
  const cues = [
    cue("far-left", 0),
    cue("fade-in", 290, { fadeUp: 1 }),
    cue("edge-left", 297),
    cue("edge-right", 545),
    cue("far-right", 550),
  ];
  const shown = markers(cues, types, scrolled, 48000, "30", []).map((marker) => marker.cue.id);
  expect(shown).toEqual(["fade-in", "edge-left", "edge-right"]);
});

test("a drag in pixels becomes whole frames", () => {
  expect(frameDelta(view, 48000, "30", 100, 110)).toBe(3);
  expect(frameDelta(view, 48000, "30", 100, 104)).toBe(1);
  expect(frameDelta(view, 48000, "30", 100, 101)).toBe(0);
  expect(frameDelta(view, 48000, "30", 110, 100)).toBe(-3);
  expect(frameDelta(view, 48000, "30", 100, 105)).toBe(2);
  expect(frameDelta(view, 48000, "30", 105, 100)).toBe(-2);
});

test("a range runs between the anchor and the target in time order", () => {
  const cues = [cue("a", 0), cue("b", 10), cue("c", 20), cue("d", 30)];
  expect(rangeBetween(cues, "d", "b")).toEqual(["b", "c", "d"]);
  expect(rangeBetween(cues, "a", "c")).toEqual(["a", "b", "c"]);
  expect(rangeBetween(cues, null, "c")).toEqual(["c"]);
  expect(rangeBetween(cues, "gone", "c")).toEqual(["c"]);
});
