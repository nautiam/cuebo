import { expect, test } from "vitest";
import {
  addCues,
  type CueClip,
  clipFromCues,
  copyCues,
  editableCueIds,
  findCueAt,
  groupDelta,
  moveCues,
  pasteClip,
  removeCues,
  renumberCues,
  setCueType,
  updateCue,
} from "./cues";
import { resolveFollowers } from "./followers";
import type { Cue, CueType, FrameRate, ProjectDocument, Track } from "./model";

function ids(prefix = "n") {
  let n = 0;
  return () => `${prefix}${++n}`;
}

function track(id: string, frameRate: FrameRate = "30"): Track {
  return {
    id,
    name: id,
    color: "#4C8DFF",
    media: { main: null, aux1: null, aux2: null },
    frameRate,
    offsetFrames: 0,
    ltcChannels: [],
    preRollSeconds: 0,
    endOfTrack: null,
    hiddenCueTypes: [],
  };
}

function type(id: string, name: string, flags: Partial<CueType> = {}): CueType {
  return { id, name, color: "#F2B33D", hidden: false, locked: false, osc: "", ...flags };
}

function cue(id: string, frame: number, typeId = "light", more: Partial<Cue> = {}): Cue {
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

function doc(cues: Cue[] = [], more: Partial<ProjectDocument> = {}): ProjectDocument {
  return {
    tracks: [track("t1"), track("t2", "25")],
    cueTypes: [
      type("light", "Lighting"),
      type("sound", "Sound"),
      type("locked", "Pyro", { locked: true }),
    ],
    cues,
    cueTypeVisibility: "project",
    ...more,
  };
}

const frames = (d: ProjectDocument) => Object.fromEntries(d.cues.map((c) => [c.id, c.frame]));

test("added cues take the given values and empty defaults", () => {
  const result = addCues(
    doc(),
    [
      { trackId: "t1", typeId: "light", frame: 60 },
      { trackId: "t1", typeId: "sound", frame: 90, label: "Go", number: "1", fadeUp: 2 },
    ],
    ids(),
  );
  expect(result.ids).toEqual(["n1", "n2"]);
  expect(result.doc.cues[0]).toEqual(cue("n1", 60));
  expect(result.doc.cues[1]).toEqual(
    cue("n2", 90, "sound", { label: "Go", number: "1", fadeUp: 2 }),
  );
});

test("a cue for a missing track or type, or a bad frame, is not added", () => {
  const base = doc();
  const result = addCues(
    base,
    [
      { trackId: "nope", typeId: "light", frame: 1 },
      { trackId: "t1", typeId: "nope", frame: 1 },
      { trackId: "t1", typeId: "light", frame: -1 },
      { trackId: "t1", typeId: "light", frame: 1.5 },
    ],
    ids(),
  );
  expect(result).toEqual({ doc: base, ids: [] });
  expect(result.doc).toBe(base);
});

test("a cue is found by track, type and frame", () => {
  const base = doc([cue("a", 10), cue("b", 10, "sound")]);
  expect(findCueAt(base, "t1", "sound", 10)?.id).toBe("b");
  expect(findCueAt(base, "t1", "sound", 11)).toBeUndefined();
  expect(findCueAt(base, "t2", "sound", 10)).toBeUndefined();
});

test("a group moves as one and stops at the first frame", () => {
  const base = doc([cue("a", 10), cue("b", 40)]);
  expect(frames(moveCues(base, ["a", "b"], -25, null))).toEqual({ a: 0, b: 30 });
});

test("a group moves as one and stops at the last frame", () => {
  const base = doc([cue("a", 60), cue("b", 90)]);
  expect(frames(moveCues(base, ["a", "b"], 25, 100))).toEqual({ a: 70, b: 100 });
});

test("without a known length a group moves freely forward", () => {
  const base = doc([cue("a", 60), cue("b", 90)]);
  expect(frames(moveCues(base, ["a", "b"], 10_000, null))).toEqual({ a: 10_060, b: 10_090 });
});

test("a move that goes nowhere returns the same document", () => {
  const base = doc([cue("a", 0), cue("b", 100)]);
  expect(moveCues(base, ["a"], -5, 100)).toBe(base);
  expect(moveCues(base, ["b"], 5, 100)).toBe(base);
  expect(moveCues(base, ["a", "b"], 0, 100)).toBe(base);
  expect(moveCues(base, [], 5, 100)).toBe(base);
  expect(moveCues(base, ["nope"], 5, 100)).toBe(base);
});

test("cues past the end of a shorter track can only move back", () => {
  const base = doc([cue("a", 150)]);
  expect(moveCues(base, ["a"], 5, 100)).toBe(base);
  expect(frames(moveCues(base, ["a"], -60, 100))).toEqual({ a: 90 });
});

test("cues of a locked type do not move, change, renumber or go away", () => {
  const base = doc([cue("a", 10), cue("k", 20, "locked"), cue("b", 30)]);
  const all = ["a", "k", "b"];
  expect(editableCueIds(base, [...all, "nope", "a"])).toEqual(["a", "b"]);
  expect(frames(moveCues(base, all, 5, null))).toEqual({ a: 15, k: 20, b: 35 });
  expect(updateCue(base, "k", { label: "x" })).toBe(base);
  const { doc: numbered } = renumberCues(base, all, "1", "1");
  expect(numbered.cues.map((c) => c.number)).toEqual(["1", null, "2"]);
  expect(removeCues(base, all).cues.map((c) => c.id)).toEqual(["k"]);
  expect(copyCues(base, ["k"], 5, null, ids())).toEqual({ doc: base, ids: [], skipped: 0 });
});

test("an update changes the named fields, and an empty one changes nothing", () => {
  const base = doc([cue("a", 10)]);
  const next = updateCue(base, "a", { label: "Go", fadeUp: 1, fadeDown: 2 });
  expect(next.cues[0]).toEqual(cue("a", 10, "light", { label: "Go", fadeUp: 1, fadeDown: 2 }));
  expect(updateCue(base, "a", { label: "" })).toBe(base);
  expect(updateCue(base, "nope", { label: "x" })).toBe(base);
});

test("a copy gets new ids and leaves the original", () => {
  const base = doc([cue("a", 10, "light", { label: "one" }), cue("b", 40)]);
  const result = copyCues(base, ["a", "b"], 100, null, ids());
  expect(result.ids).toEqual(["n1", "n2"]);
  expect(frames(result.doc)).toEqual({ a: 10, b: 40, n1: 110, n2: 140 });
  expect(result.doc.cues[2]?.label).toBe("one");
  expect(copyCues(base, ["a"], 0, null, ids())).toEqual({ doc: base, ids: [], skipped: 0 });
});

test("a copy does not land on a cue of its type, and the rest of the copy does", () => {
  const base = doc([cue("a", 100), cue("b", 130)]);
  const result = copyCues(base, ["a", "b"], 30, null, ids());
  expect(result.ids).toEqual(["n1"]);
  expect(result.skipped).toBe(1);
  expect(frames(result.doc)).toEqual({ a: 100, b: 130, n1: 160 });
  const keys = result.doc.cues.map((c) => `${c.trackId}@${c.typeId}@${c.frame}`);
  expect(new Set(keys).size).toBe(keys.length);
});

test("a copy still lands on a cue of another type, or of its type on another track", () => {
  const base = doc([
    cue("a", 100),
    cue("b", 130, "sound"),
    cue("c", 130, "light", { trackId: "t2" }),
  ]);
  const result = copyCues(base, ["a"], 30, null, ids());
  expect(result.ids).toEqual(["n1"]);
  expect(result.doc.cues.map((c) => [c.id, c.frame])).toContainEqual(["n1", 130]);
});

test("a copy where every cue would land on one of its type changes nothing", () => {
  const base = doc([cue("a", 100), cue("b", 130)]);
  const result = copyCues(base, ["a"], 30, null, ids());
  expect(result.doc).toBe(base);
  expect(result.ids).toEqual([]);
  expect(result.skipped).toBe(1);
});

test("a copy leaves out the cues of a locked type and counts them", () => {
  const base = doc([cue("a", 100), cue("k", 110, "locked")]);
  const result = copyCues(base, ["a", "k"], 30, null, ids());
  expect(result.skipped).toBe(1);
  expect(frames(result.doc)).toEqual({ a: 100, k: 110, n1: 130 });
});

test("renumbering writes the series in the order given", () => {
  const base = doc([cue("a", 10), cue("b", 20), cue("c", 30)]);
  const { doc: next } = renumberCues(base, ["c", "a", "b"], "10", "0.5");
  expect(Object.fromEntries(next.cues.map((c) => [c.id, c.number]))).toEqual({
    c: "10",
    a: "10.5",
    b: "11",
  });
});

test("renumbering past the largest cue number writes nothing", () => {
  const base = doc([cue("a", 10), cue("k", 20, "locked"), cue("b", 30)]);
  const all = ["a", "k", "b"];
  expect(renumberCues(base, all, "99999", "1")).toEqual({ doc: base, fits: false });
  const last = renumberCues(base, all, "99998", "1");
  expect(last.fits).toBe(true);
  expect(last.doc.cues.map((c) => c.number)).toEqual(["99998", null, "99999"]);
});

test("a clip keeps spacing and lands with its first cue at the frame", () => {
  const base = doc([cue("a", 100), cue("b", 130, "sound"), cue("c", 190)]);
  const clip = clipFromCues(base, ["c", "a", "b"]);
  expect(clip?.rate).toBe("30");
  expect(clip?.cues.map((c) => c.offsetFrames)).toEqual([0, 30, 90]);
  const result = pasteClip(base, clip as CueClip, "t1", 500, null, ids());
  expect(result.skipped).toBe(0);
  expect(result.ids).toHaveLength(3);
  expect(result.doc.cues.slice(3).map((c) => [c.frame, c.typeId])).toEqual([
    [500, "light"],
    [530, "sound"],
    [590, "light"],
  ]);
  expect(clipFromCues(base, [])).toBeNull();
  expect(clipFromCues(base, ["nope"])).toBeNull();
});

test("a clip pasted past the end of the track drops what does not fit", () => {
  const base = doc([cue("a", 100), cue("b", 130), cue("c", 190)]);
  const clip = clipFromCues(base, ["a", "b", "c"]) as CueClip;
  const result = pasteClip(base, clip, "t1", 500, 550, ids());
  expect(result.ids).toHaveLength(2);
  expect(result.skipped).toBe(1);
});

test("a clip from another frame rate keeps real time", () => {
  const base = doc([cue("a", 0), cue("b", 30)]);
  const clip = clipFromCues(base, ["a", "b"]) as CueClip;
  const result = pasteClip(base, clip, "t2", 50, null, ids());
  expect(result.doc.cues.slice(2).map((c) => [c.trackId, c.frame])).toEqual([
    ["t2", 50],
    ["t2", 75],
  ]);
});

test("a clip brings its cue type when the project has none of that name", () => {
  const clip: CueClip = {
    rate: "30",
    cues: [
      { ...blank, type: { name: "Lasers", color: "#00FF00" }, offsetFrames: 0 },
      { ...blank, type: { name: "LIGHTING", color: "#000000" }, offsetFrames: 10 },
      { ...blank, type: { name: "lasers", color: "#FF0000" }, offsetFrames: 20 },
    ],
  };
  const result = pasteClip(doc(), clip, "t1", 0, null, ids());
  expect(result.doc.cueTypes.map((t) => t.name)).toEqual(["Lighting", "Sound", "Pyro", "Lasers"]);
  expect(result.doc.cueTypes[3]?.color).toBe("#00FF00");
  const lasers = result.doc.cueTypes[3]?.id;
  expect(result.doc.cues.map((c) => c.typeId)).toEqual([lasers, "light", lasers]);
});

test("pasting into a locked type is skipped and counted", () => {
  const clip: CueClip = {
    rate: "30",
    cues: [{ ...blank, type: { name: "pyro", color: "#000000" }, offsetFrames: 0 }],
  };
  const base = doc();
  const result = pasteClip(base, clip, "t1", 0, null, ids());
  expect(result).toEqual({ doc: base, ids: [], skipped: 1 });
  expect(result.doc).toBe(base);
  expect(pasteClip(base, clip, "nope", 0, null, ids()).skipped).toBe(1);
});

const blank = {
  label: "",
  number: null,
  fadeUp: null,
  fadeDown: null,
  fadeToNext: false,
  note: "",
  trigger: null,
  osc: "",
  command: "",
};

test("per track, a paste skips only the types hidden on the track it lands on", () => {
  const base = doc([cue("a", 0), cue("b", 10, "sound")], {
    cueTypeVisibility: "perTrack",
    tracks: [{ ...track("t1"), hiddenCueTypes: ["sound"] }, track("t2")],
  });
  const clip = clipFromCues(base, ["a", "b"]) as CueClip;
  const onT1 = pasteClip(base, clip, "t1", 100, null, ids());
  expect(onT1.skipped).toBe(1);
  const onT2 = pasteClip(base, clip, "t2", 100, null, ids());
  expect(onT2.doc.cues.slice(2).map((c) => c.typeId)).toEqual(["light", "sound"]);
  expect(onT2.skipped).toBe(0);
});

test("pasting into a hidden type or one left out of solo is skipped and counted", () => {
  const base = doc([cue("a", 0), cue("b", 10, "sound")], {
    cueTypes: [type("light", "Lighting"), type("sound", "Sound", { hidden: true })],
  });
  const clip = clipFromCues(base, ["a", "b"]) as CueClip;
  const hidden = pasteClip(base, clip, "t1", 100, null, ids());
  expect(hidden.doc.cues.slice(2).map((c) => c.typeId)).toEqual(["light"]);
  expect(hidden.skipped).toBe(1);

  const lasers: CueClip = {
    rate: "30",
    cues: [
      { ...blank, type: { name: "Lighting", color: "#000000" }, offsetFrames: 0 },
      { ...blank, type: { name: "Lasers", color: "#00FF00" }, offsetFrames: 5 },
    ],
  };
  const soloed = pasteClip(doc(), lasers, "t1", 100, null, ids(), ["sound"]);
  expect(soloed).toMatchObject({ ids: [], skipped: 2 });
  const inSolo = pasteClip(doc(), lasers, "t1", 100, null, ids(), ["light"]);
  expect(inSolo.skipped).toBe(1);
  expect(inSolo.doc.cueTypes.map((t) => t.name)).toEqual(["Lighting", "Sound", "Pyro"]);
});

test("a pasted cue that would land on a cue of its type is skipped and counted", () => {
  const base = doc([cue("a", 100), cue("b", 130, "sound")]);
  const clip = clipFromCues(base, ["a", "b"]) as CueClip;
  const again = pasteClip(base, clip, "t1", 100, null, ids());
  expect(again).toMatchObject({ ids: [], skipped: 2 });
  // The cue of the other type on that frame is not in the way.
  const shifted = pasteClip(base, clip, "t1", 70, null, ids());
  expect(shifted.doc.cues.slice(2).map((c) => [c.frame, c.typeId])).toEqual([
    [70, "light"],
    [100, "sound"],
  ]);
  const twice: CueClip = {
    rate: "30",
    cues: [
      { ...blank, type: { name: "Sound", color: "#000000" }, offsetFrames: 0 },
      { ...blank, type: { name: "Sound", color: "#000000" }, offsetFrames: 0 },
    ],
  };
  expect(pasteClip(base, twice, "t1", 400, null, ids())).toMatchObject({ skipped: 1 });
});

test("a group of two hundred thousand cues has its ends found without spreading it", () => {
  const cues = Array.from({ length: 200_000 }, (_, i) => ({ frame: 100 + (i % 5000) }) as Cue);
  // First cue at 100, last at 5099: a step back stops at the start, a step on at the end.
  expect(groupDelta(cues, -500, null)).toBe(-100);
  expect(groupDelta(cues, 500, 5200)).toBe(101);
  expect(groupDelta(cues, 50, null)).toBe(50);
});

test("a new type keeps the cue's time, number, label, fade, note and messages", () => {
  const before = doc([
    cue("a", 30, "light", {
      number: "4",
      label: "Go",
      fadeUp: 2,
      note: "n",
      osc: "/x",
      command: "c",
    }),
    cue("b", 60, "light"),
  ]);
  const after = setCueType(before, ["a"], "sound");
  expect(after.cues[0]).toEqual({ ...before.cues[0], typeId: "sound" });
  expect(after.cues[1]).toBe(before.cues[1]);
});

test("a locked cue, a locked type, an unknown type or the same type changes nothing", () => {
  const before = doc([cue("a", 30, "light"), cue("p", 60, "locked")]);
  expect(setCueType(before, ["p"], "sound")).toBe(before);
  expect(setCueType(before, ["a"], "locked")).toBe(before);
  expect(setCueType(before, ["a"], "gone")).toBe(before);
  expect(setCueType(before, ["a"], "light")).toBe(before);
});

test("a cue is not moved onto a frame where its new type already has a cue", () => {
  const before = doc([
    cue("a", 30, "light"),
    cue("s", 30, "sound"),
    cue("b", 60, "light"),
    cue("c", 60, "light", { trackId: "t2" }),
  ]);
  const after = setCueType(before, ["a", "b", "c"], "sound");
  expect(after.cues.map((one) => one.typeId)).toEqual(["light", "sound", "sound", "sound"]);
});

test("a follow-on cue keeps its time under its new type, or becomes a TC cue with nothing to follow", () => {
  const before = doc([
    cue("l1", 0, "light"),
    cue("f", 60, "light", { trigger: { kind: "withPrevious", delaySeconds: 2 } }),
    cue("s1", 30, "sound"),
    cue("g", 90, "light", { trigger: { kind: "withPrevious", delaySeconds: 3 } }),
  ]);
  const after = setCueType(before, ["f"], "sound");
  expect(after.cues.find((one) => one.id === "f")).toMatchObject({
    typeId: "sound",
    frame: 60,
    trigger: { kind: "withPrevious", delaySeconds: 1 },
  });
  const alone = setCueType(
    doc([
      cue("l1", 0),
      cue("f", 60, "light", { trigger: { kind: "withPrevious", delaySeconds: 2 } }),
    ]),
    ["f"],
    "sound",
  );
  expect(alone.cues.find((one) => one.id === "f")).toMatchObject({ frame: 60, trigger: null });
});

test("a follow-on cue whose delay cannot hold it under its new type becomes a TC cue in place", () => {
  const before = doc([
    cue("s1", 0, "sound", { fadeUp: 10 }),
    cue("l1", 0, "light"),
    cue("f", 60, "light", { trigger: { kind: "afterPrevious", delaySeconds: 2 } }),
  ]);
  const after = resolveFollowers(before, setCueType(before, ["f"], "sound"));
  expect(after.cues.find((one) => one.id === "f")).toMatchObject({
    typeId: "sound",
    frame: 60,
    trigger: null,
  });
});

test("a follow-on cue of the new type follows the retyped cue; one left behind becomes TC", () => {
  const before = doc([
    cue("s1", 0, "sound"),
    cue("sf", 90, "sound", { trigger: { kind: "withPrevious", delaySeconds: 3 } }),
    cue("l1", 0, "light"),
    cue("x", 30, "light"),
    cue("lf", 60, "light", { trigger: { kind: "withPrevious", delaySeconds: 1 } }),
  ]);
  const after = resolveFollowers(before, setCueType(before, ["x"], "sound"));
  const of = (id: string) => after.cues.find((one) => one.id === id);
  expect(of("x")).toMatchObject({ typeId: "sound", frame: 30 });
  // sf now follows x, 3 s after it.
  expect(of("sf")).toMatchObject({ frame: 120, trigger: { kind: "withPrevious" } });
  expect(of("lf")).toMatchObject({ frame: 60, trigger: null });
});

test("each retyped follow-on cue is judged alone: a later one that keeps its place stays a follower", () => {
  const before = doc([
    cue("s1", 0, "sound", { fadeUp: 10 }),
    cue("l1", 0, "light"),
    cue("f1", 60, "light", { trigger: { kind: "afterPrevious", delaySeconds: 2 } }),
    cue("f2", 90, "light", { trigger: { kind: "withPrevious", delaySeconds: 1 } }),
  ]);
  const after = resolveFollowers(before, setCueType(before, ["f1", "f2"], "sound"));
  const of = (id: string) => after.cues.find((one) => one.id === id);
  expect(of("f1")).toMatchObject({ frame: 60, trigger: null });
  expect(of("f2")).toMatchObject({ frame: 90, trigger: { kind: "withPrevious", delaySeconds: 1 } });
});
