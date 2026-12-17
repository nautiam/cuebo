import { expect, test } from "vitest";
import { dropSlots, hiddenTypeIds, isShown, shownOnAny, shownTypes } from "./cueQueries";
import { removeCueType } from "./cueTypes";
import type { Cue, CueType, ProjectDocument, Track } from "./model";
import { addTrack, duplicateTrack } from "./tracks";
import {
  copyTypeVisibility,
  resetToUsedTypes,
  setCueTypeShown,
  setCueTypeVisibility,
  tidyVisibility,
} from "./visibility";

function type(id: string, hidden = false): CueType {
  return { id, name: id, color: "#F2B33D", hidden, locked: false, osc: "" };
}

function track(id: string, hiddenCueTypes: string[] = []): Track {
  return {
    id,
    name: id,
    color: "#4C8DFF",
    media: { main: null, aux1: null, aux2: null },
    frameRate: "30",
    offsetFrames: 0,
    preRollSeconds: 0,
    endOfTrack: null,
    ltcChannels: [],
    hiddenCueTypes,
  };
}

function cue(id: string, trackId: string, typeId: string): Cue {
  return {
    id,
    trackId,
    frame: 0,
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
  };
}

function perTrack(): ProjectDocument {
  return {
    tracks: [track("t1", ["b"]), track("t2", ["a", "c"])],
    cueTypes: [type("a"), type("b"), type("c")],
    cues: [],
    cueTypeVisibility: "perTrack",
  };
}

function projectWide(): ProjectDocument {
  return {
    tracks: [track("t1", ["a"]), track("t2")],
    cueTypes: [type("a"), type("b", true), type("c")],
    cues: [],
    cueTypeVisibility: "project",
  };
}

const ids = (types: readonly CueType[]) => types.map((t) => t.id);
const lists = (doc: ProjectDocument) => doc.tracks.map((t) => t.hiddenCueTypes);
const flags = (doc: ProjectDocument) => doc.cueTypes.map((t) => !isShown(doc, null, t.id));

test("per track, each track shows what it does not hide", () => {
  const doc = perTrack();
  expect(ids(shownTypes(doc, "t1"))).toEqual(["a", "c"]);
  expect(ids(shownTypes(doc, "t2"))).toEqual(["b"]);
  expect(isShown(doc, "t1", "b")).toBe(false);
  expect(isShown(doc, "t2", "b")).toBe(true);
  expect(hiddenTypeIds(doc, "t2")).toEqual(["a", "c"]);
});

test("per track, with no track every type shows", () => {
  const doc = perTrack();
  expect(ids(shownTypes(doc, null))).toEqual(["a", "b", "c"]);
  expect(isShown(doc, "gone", "b")).toBe(true);
  expect(hiddenTypeIds(doc, null)).toEqual([]);
});

test("project wide, the type's own flag counts and the track lists do not", () => {
  const doc = projectWide();
  expect(ids(shownTypes(doc, "t1"))).toEqual(["a", "c"]);
  expect(ids(shownTypes(doc, null))).toEqual(["a", "c"]);
  expect(hiddenTypeIds(doc, "t2")).toEqual(["b"]);
});

test("a type that is not there is not shown", () => {
  expect(isShown(perTrack(), "t1", "nope")).toBe(false);
  expect(isShown(projectWide(), null, "nope")).toBe(false);
});

test("the keys 1 to 0 are the first ten types shown on the track", () => {
  const cueTypes = Array.from({ length: 12 }, (_, i) => type(`k${i + 1}`));
  const doc: ProjectDocument = {
    tracks: [track("t1", ["k1"]), track("t2", ["k2", "k3"])],
    cueTypes,
    cues: [],
    cueTypeVisibility: "perTrack",
  };
  expect(ids(dropSlots(doc, "t1"))).toEqual(cueTypes.slice(1, 11).map((t) => t.id));
  expect(ids(dropSlots(doc, "t2"))[1]).toBe("k4");
  expect(ids(dropSlots(doc, "t2"))).toHaveLength(10);
});

test("an export chooses a type shown on at least one of the tracks", () => {
  const doc = perTrack();
  expect(shownOnAny(doc, ["t1"], "b")).toBe(false);
  expect(shownOnAny(doc, ["t1", "t2"], "b")).toBe(true);
  expect(shownOnAny(doc, ["t2"], "a")).toBe(false);
  expect(shownOnAny(doc, [], "a")).toBe(false);
});

test("per track, showing or hiding a type changes only that track", () => {
  const doc = perTrack();
  const hidden = setCueTypeShown(doc, "t1", "c", false);
  expect(lists(hidden)).toEqual([
    ["b", "c"],
    ["a", "c"],
  ]);
  const shown = setCueTypeShown(hidden, "t2", "a", true);
  expect(lists(shown)).toEqual([["b", "c"], ["c"]]);
  expect(shown.cueTypes).toBe(doc.cueTypes);
});

test("the hidden list keeps the order of the types", () => {
  const doc = setCueTypeShown(setCueTypeShown(perTrack(), "t1", "c", false), "t1", "a", false);
  expect(lists(doc)[0]).toEqual(["a", "b", "c"]);
});

test("a change that changes nothing gives the same document", () => {
  const doc = perTrack();
  expect(setCueTypeShown(doc, "t1", "b", false)).toBe(doc);
  expect(setCueTypeShown(doc, "t1", "a", true)).toBe(doc);
  expect(setCueTypeShown(doc, null, "a", false)).toBe(doc);
  expect(setCueTypeShown(doc, "gone", "a", false)).toBe(doc);
  expect(setCueTypeShown(doc, "t1", "nope", false)).toBe(doc);
  expect(setCueTypeVisibility(doc, "perTrack")).toBe(doc);
});

test("project wide, showing or hiding sets the type for every track", () => {
  const doc = projectWide();
  const changed = setCueTypeShown(doc, "t2", "a", false);
  expect(flags(changed)).toEqual([true, true, false]);
  expect(changed.tracks).toBe(doc.tracks);
  expect(flags(setCueTypeShown(changed, null, "b", true))).toEqual([true, false, false]);
});

test("going per track copies what was hidden to every track, so nothing changes on screen", () => {
  const doc = projectWide();
  const changed = setCueTypeVisibility(doc, "perTrack");
  expect(changed.cueTypeVisibility).toBe("perTrack");
  expect(lists(changed)).toEqual([["b"], ["b"]]);
  for (const id of ["t1", "t2"]) {
    expect(ids(shownTypes(changed, id))).toEqual(ids(shownTypes(doc, id)));
  }
});

test("going project wide hides a type only when every track hides it", () => {
  const doc: ProjectDocument = {
    ...perTrack(),
    tracks: [track("t1", ["a", "b"]), track("t2", ["a", "c"])],
  };
  const changed = setCueTypeVisibility(doc, "project");
  expect(changed.cueTypeVisibility).toBe("project");
  expect(flags(changed)).toEqual([true, false, false]);
});

test("going project wide with no track shows every type, as it showed before", () => {
  const doc: ProjectDocument = { ...perTrack(), tracks: [], cueTypes: [type("a", true)] };
  expect(flags(setCueTypeVisibility(doc, "project"))).toEqual([false]);
});

test("reset to used types: per track, each track shows only the types it has cues of", () => {
  const doc: ProjectDocument = {
    ...perTrack(),
    cues: [cue("x", "t1", "a"), cue("y", "t1", "c"), cue("z", "t2", "b")],
  };
  expect(lists(resetToUsedTypes(doc))).toEqual([["b"], ["a", "c"]]);
});

test("reset to used types: project wide, the types no track has cues of are hidden", () => {
  const doc: ProjectDocument = {
    ...projectWide(),
    cues: [cue("x", "t1", "b"), cue("y", "t2", "b")],
  };
  expect(flags(resetToUsedTypes(doc))).toEqual([true, false, true]);
});

test("reading tidies the lists: ids that are not types go, doubles go, types order them", () => {
  const doc: ProjectDocument = {
    ...perTrack(),
    tracks: [track("t1", ["c", "gone", "a", "c"]), track("t2", ["b"])],
  };
  const tidied = tidyVisibility(doc);
  expect(lists(tidied)).toEqual([["a", "c"], ["b"]]);
  expect(tidied.tracks[1]).toBe(doc.tracks[1]);
  expect(tidyVisibility(tidied)).toBe(tidied);
});

test("a removed type leaves every track's list", () => {
  const doc = removeCueType(perTrack(), "a");
  expect(lists(doc)).toEqual([["b"], ["c"]]);
});

test("a new track hides what it is given; a duplicate keeps the original's", () => {
  let n = 0;
  const newId = () => `n${++n}`;
  const input = { mediaPath: null, frameRate: "30", preRollSeconds: 0 } as const;
  const added = addTrack(perTrack(), input, newId, ["b", "c"]);
  expect(added.tracks.at(-1)?.hiddenCueTypes).toEqual(["b", "c"]);
  expect(addTrack(perTrack(), input, newId).tracks.at(-1)?.hiddenCueTypes).toEqual([]);
  const copy = duplicateTrack(perTrack(), "t2", "copy", newId);
  expect(copy.doc.tracks[2]?.hiddenCueTypes).toEqual(["a", "c"]);
});

test("copying a track's visibility makes every track hide what it hides", () => {
  const doc: ProjectDocument = {
    ...perTrack(),
    tracks: [track("t1", ["b"]), track("t2", ["a", "c"]), track("t3")],
  };
  const copied = copyTypeVisibility(doc, "t2");
  expect(lists(copied)).toEqual([
    ["a", "c"],
    ["a", "c"],
    ["a", "c"],
  ]);
  // The track copied from is left as it was.
  expect(copied.tracks[1]).toBe(doc.tracks[1]);
  expect(copyTypeVisibility(copied, "t1")).toBe(copied);
});

test("copying visibility changes nothing project wide or from a track that is not there", () => {
  const wide = projectWide();
  expect(copyTypeVisibility(wide, "t1")).toBe(wide);
  const doc = perTrack();
  expect(copyTypeVisibility(doc, "gone")).toBe(doc);
});
