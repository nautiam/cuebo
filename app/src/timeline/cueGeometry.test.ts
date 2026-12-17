import { expect, test } from "vitest";
import type { Cue, CueType } from "../backend/port";
import { fadeFrames } from "../document/cueQueries";
import { sampleAtFrame } from "../timecode/timecode";
import { frameDelta, markers, rangeBetween } from "./cueGeometry";
import { type View, xAtSample } from "./geometry";

const types: CueType[] = [
  { id: "light", name: "Lighting", color: "#F2B33D", hidden: false, locked: false, osc: "" },
  { id: "pyro", name: "Pyro", color: "#F2736B", hidden: false, locked: true, osc: "" },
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
    trigger: null,
    osc: "",
    command: "",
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

test("fade widths match fadeFrames cue by cue, with mixed types, shared frames and fades", () => {
  const all: CueType[] = [
    ...types,
    { id: "smoke", name: "Smoke", color: "#999999", hidden: false, locked: false, osc: "" },
  ];
  const list: Cue[] = [];
  for (let i = 0; i < 300; i++) {
    const typeId = all[i % 3]?.id ?? "light";
    // Six cues to a frame, two of each type, and some frames with one cue.
    const frame = i < 240 ? Math.floor(i / 6) * 5 : 200 + i;
    const extra: Partial<Cue> =
      i % 5 === 0 ? { fadeToNext: true } : i % 5 === 1 ? { fadeUp: 0.5 } : {};
    list.push(cue(`c${i}`, frame, { typeId, ...extra }));
  }
  list.sort((a, b) => a.frame - b.frame);
  const wide: View = { startSample: 0, samplesPerPixel: 480, widthPx: 100_000 };
  const shown = markers(list, all, wide, 48000, "30", []);
  expect(shown).toHaveLength(300);
  for (const marker of shown) {
    const fade = fadeFrames(list, marker.cue, "30");
    const x = xAtSample(wide, sampleAtFrame(marker.cue.frame, 48000, "30"));
    const end = xAtSample(wide, sampleAtFrame(marker.cue.frame + fade, 48000, "30"));
    expect(marker.fadeWidthPx).toBe(fade > 0 ? end - x : 0);
  }
  expect(shown.some((marker) => marker.cue.fadeToNext && marker.fadeWidthPx > 0)).toBe(true);
});

test("markers does not search the cues once for every fade-to-next cue", () => {
  const list = Array.from({ length: 2000 }, (_, i) => cue(`c${i}`, i, { fadeToNext: true }));
  const original = Array.prototype.find;
  let searches = 0;
  Array.prototype.find = function (this: unknown[], ...args: Parameters<typeof original>) {
    if (this === list) searches += 1;
    return original.apply(this, args);
  } as typeof Array.prototype.find;
  try {
    markers(list, types, view, 48000, "30", []);
  } finally {
    Array.prototype.find = original;
  }
  expect(searches).toBeLessThan(10);
});
