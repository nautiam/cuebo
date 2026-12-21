import { expect, test } from "vitest";
import {
  cueByNumber,
  currentCueIndex,
  dropSlots,
  fadeFramesBefore,
  formatCountdown,
  nextCueIndex,
  shownTypes,
  trackCues,
} from "./cueQueries";
import type { Cue, CueType, ProjectDocument } from "./model";

function type(id: string, flags: Partial<CueType> = {}): CueType {
  return { id, name: id, color: "#F2B33D", hidden: false, locked: false, osc: "", ...flags };
}

function cue(id: string, frame: number, typeId = "a", more: Partial<Cue> = {}): Cue {
  return {
    id,
    trackId: "t1",
    frame,
    typeId,
    label: "",
    number: null,
    fadeUp: null,
    fadeDown: null,
    fadeToNext: false,
    note: "",
    trigger: null,
    osc: "",
    command: "",
    ...more,
  };
}

function doc(cues: Cue[], cueTypes = [type("a"), type("b"), type("c")]): ProjectDocument {
  return { tracks: [], cueTypes, cues, cueTypeVisibility: "project" };
}

const idsOf = (cues: readonly Cue[]) => cues.map((c) => c.id);

test("track cues come in time order, then type order", () => {
  const cues = [
    cue("late", 30),
    cue("b10", 10, "b"),
    cue("a10", 10, "a"),
    cue("a10again", 10, "a"),
    cue("other", 5, "a", { trackId: "t2" }),
    cue("early", 0, "c"),
  ];
  expect(idsOf(trackCues(doc(cues), "t1", null))).toEqual([
    "early",
    "a10",
    "a10again",
    "b10",
    "late",
  ]);
  expect(trackCues(doc(cues), null, null)).toEqual([]);
});

test("hidden types and types outside the solo are left out", () => {
  const cues = [cue("x", 1, "a"), cue("y", 2, "b"), cue("z", 3, "c"), cue("lost", 4, "gone")];
  const types = [type("a"), type("b", { hidden: true }), type("c")];
  expect(idsOf(trackCues(doc(cues, types), "t1", null))).toEqual(["x", "z"]);
  expect(idsOf(trackCues(doc(cues, types), "t1", ["c", "b"]))).toEqual(["z"]);
  expect(idsOf(trackCues(doc(cues, types), "t1", []))).toEqual([]);
});

test("the same document, track and solo give back the same list", () => {
  const project = doc([cue("x", 1), cue("y", 2, "b")]);
  const first = trackCues(project, "t1", null);
  expect(trackCues(project, "t1", null)).toBe(first);
  expect(trackCues({ ...project }, "t1", null)).toBe(first);
  expect(trackCues(project, "t1", ["b"])).not.toBe(first);
  expect(trackCues(project, "t1", ["b"])).toBe(trackCues(project, "t1", ["b"]));
});

test("an edit to the cues, the types or the tracks gives a new list", () => {
  const project = doc([cue("x", 1), cue("y", 2, "b")]);
  const first = trackCues(project, "t1", null);
  const moved = { ...project, cues: [cue("x", 5), cue("y", 2, "b")] };
  expect(idsOf(trackCues(moved, "t1", null))).toEqual(["y", "x"]);
  const hidden = { ...project, cueTypes: [type("a"), type("b", { hidden: true }), type("c")] };
  expect(idsOf(trackCues(hidden, "t1", null))).toEqual(["x"]);
  const perTrack: ProjectDocument = {
    ...project,
    cueTypeVisibility: "perTrack",
    tracks: [{ id: "t1", hiddenCueTypes: ["a"] } as ProjectDocument["tracks"][number]],
  };
  expect(idsOf(trackCues(perTrack, "t1", null))).toEqual(["y"]);
  expect(trackCues(project, "t1", null)).toEqual(first);
});

test("the current cue is the last one at or before the frame", () => {
  const cues = [cue("x", 10), cue("y", 20)];
  expect(currentCueIndex(cues, 9)).toBe(-1);
  expect(currentCueIndex(cues, 10)).toBe(0);
  expect(currentCueIndex(cues, 19)).toBe(0);
  expect(currentCueIndex(cues, 20)).toBe(1);
  expect(currentCueIndex(cues, 2000)).toBe(1);
  expect(currentCueIndex([], 5)).toBe(-1);
  expect(currentCueIndex([cue("p", 10), cue("q", 10)], 10)).toBe(1);
});

test("the next cue is the first one after the frame", () => {
  const cues = [cue("x", 10), cue("y", 20)];
  expect(nextCueIndex(cues, 0)).toBe(0);
  expect(nextCueIndex(cues, 10)).toBe(1);
  expect(nextCueIndex(cues, 20)).toBe(-1);
  expect(nextCueIndex([], 0)).toBe(-1);
});

test("the first ten shown types are the drop slots", () => {
  const types = Array.from({ length: 12 }, (_, i) => type(`t${i + 1}`, { hidden: i === 1 }));
  const base = doc([], types);
  expect(shownTypes(base, null)).toHaveLength(11);
  const slots = dropSlots(base, null).map((t) => t.id);
  expect(slots).toHaveLength(10);
  expect(slots.slice(0, 2)).toEqual(["t1", "t3"]);
  expect(slots.at(-1)).toBe("t11");
});

test("a cue is found by its number, however the number was typed", () => {
  const cues = [cue("x", 1, "a", { number: "5.1" }), cue("y", 2, "a", { number: "12" })];
  expect(cueByNumber(cues, "5.10")?.id).toBe("x");
  expect(cueByNumber(cues, "12")?.id).toBe("y");
  expect(cueByNumber(cues, "5")).toBeUndefined();
  expect(cueByNumber([cue("z", 1)], "0")).toBeUndefined();
});

test("only a number the cue cell takes finds a cue", () => {
  const cues = [
    cue("t", 1, "a", { number: "10" }),
    cue("s", 2, "a", { number: "16" }),
    cue("d", 3, "a", { number: "10.5" }),
  ];
  expect(cueByNumber(cues, "1e1")).toBeUndefined();
  expect(cueByNumber(cues, "0x10")).toBeUndefined();
  expect(cueByNumber(cues, "+10")).toBeUndefined();
  expect(cueByNumber(cues, "")).toBeUndefined();
  expect(cueByNumber(cues, " 10 ")?.id).toBe("t");
  expect(cueByNumber(cues, "10,5")?.id).toBe("d");
  expect(cueByNumber(cues, "010")?.id).toBe("t");
});

test("a fade to the next cue stops at the next cue, and with none has no width", () => {
  const first = cue("x", 10, "a", { fadeToNext: true });
  expect(fadeFramesBefore(first, "30", 70)).toBe(60);
  expect(fadeFramesBefore(first, "30", undefined)).toBe(0);
});

test("a fade in seconds becomes whole frames at the track's rate", () => {
  expect(fadeFramesBefore(cue("x", 0, "a", { fadeUp: 2 }), "30", undefined)).toBe(60);
  expect(fadeFramesBefore(cue("x", 0, "a", { fadeUp: 1 }), "29.97", undefined)).toBe(29);
  expect(fadeFramesBefore(cue("x", 0, "a", { fadeUp: 0.05 }), "25", undefined)).toBe(1);
  expect(fadeFramesBefore(cue("x", 0), "25", undefined)).toBe(0);
  // A later cue does not cut a fade in seconds.
  expect(fadeFramesBefore(cue("x", 0, "a", { fadeUp: 2 }), "30", 10)).toBe(60);
});

test("countdown text", () => {
  expect(formatCountdown(1.14)).toBe("1.1s");
  expect(formatCountdown(2.9)).toBe("2.9s");
  expect(formatCountdown(0)).toBe("0.0s");
  expect(formatCountdown(59.96)).toBe("59.9s");
  expect(formatCountdown(60)).toBe("1:00");
  expect(formatCountdown(75.04)).toBe("1:15");
  expect(formatCountdown(3723)).toBe("1:02:03");
});
