import { act } from "@testing-library/react";
import { beforeEach, expect, test } from "vitest";
import type { Cue, ProjectDocument } from "../backend/port";
import { DEFAULT_SETTINGS } from "../backend/port";
import { useDocument } from "../document/store";
import { sampleProject } from "../test/app";
import { commitCell, nextCell, shownCells } from "./cells";
import { exitSolo } from "./session";

function cue(doc: ProjectDocument, id: string, frame: number, typeIndex: number): Cue {
  return {
    id,
    trackId: doc.tracks[0]?.id ?? "",
    frame,
    typeId: doc.cueTypes[typeIndex]?.id ?? "",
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

// Lighting, Sound, Lighting, Lighting, in time order.
function load() {
  const base = sampleProject([null]);
  const doc = {
    ...base,
    cues: [
      cue(base, "l1", 10, 0),
      cue(base, "s1", 20, 1),
      cue(base, "l2", 30, 0),
      cue(base, "l3", 40, 0),
    ],
  };
  act(() => {
    exitSolo();
    useDocument.getState().reset(doc, true);
    useDocument.getState().selectTrack(doc.tracks[0]?.id ?? null);
  });
  return doc;
}

const byId = (id: string) => useDocument.getState().document.cues.find((cue) => cue.id === id);
const numbers = () => useDocument.getState().document.cues.map((cue) => cue.number);
const steps = () => useDocument.getState().history.past.length;

beforeEach(load);

test("the number column comes first when it is shown", () => {
  const columns = DEFAULT_SETTINGS.cues.columns;
  expect(shownCells(columns)).toEqual(["number", "label", "fade", "note"]);
  expect(
    shownCells([
      { id: "note", shown: true },
      { id: "number", shown: true },
      { id: "fade", shown: true },
    ]),
  ).toEqual(["number", "label", "note", "fade"]);
  expect(
    shownCells([
      { id: "number", shown: false },
      { id: "fade", shown: false },
      { id: "note", shown: true },
    ]),
  ).toEqual(["label", "note"]);
});

test("Tab walks the cells and wraps to the next row", () => {
  const rows = ["a", "b"];
  const cells = shownCells(DEFAULT_SETTINGS.cues.columns);
  expect(nextCell(rows, cells, { cueId: "a", cell: "label" }, "next")).toEqual({
    cueId: "a",
    cell: "fade",
  });
  expect(nextCell(rows, cells, { cueId: "a", cell: "note" }, "next")).toEqual({
    cueId: "b",
    cell: "number",
  });
  expect(nextCell(rows, cells, { cueId: "b", cell: "note" }, "next")).toBeNull();
  expect(nextCell(rows, cells, { cueId: "b", cell: "number" }, "previous")).toEqual({
    cueId: "a",
    cell: "note",
  });
  expect(nextCell(rows, cells, { cueId: "a", cell: "number" }, "previous")).toBeNull();
  expect(nextCell(rows, cells, { cueId: "a", cell: "fade" }, "down")).toEqual({
    cueId: "b",
    cell: "fade",
  });
  expect(nextCell(rows, cells, { cueId: "a", cell: "fade" }, "up")).toBeNull();
  expect(nextCell(rows, cells, { cueId: "gone", cell: "fade" }, "down")).toBeNull();
});

test("typing 10+1 renumbers this row and the rows of its type below", () => {
  act(() => useDocument.getState().updateCue("l1", { number: "3" }));
  const before = steps();
  expect(commitCell("l2", "number", "10+1")).toBeNull();
  expect(numbers()).toEqual(["3", null, "10", "11"]);
  expect(steps()).toBe(before + 1);
  expect(commitCell("l1", "number", " 1 + 0.5 ")).toBeNull();
  expect(numbers()).toEqual(["1", null, "1.5", "2"]);
});

function loadTwenty() {
  const base = sampleProject([null]);
  const doc = {
    ...base,
    cues: Array.from({ length: 20 }, (_, index) => cue(base, `c${index}`, 10 + index, 0)),
  };
  act(() => {
    exitSolo();
    useDocument.getState().reset(doc, true);
    useDocument.getState().selectTrack(doc.tracks[0]?.id ?? null);
  });
}

test("a series that would pass five digits is refused and changes nothing", () => {
  loadTwenty();
  const before = steps();
  expect(commitCell("c0", "number", "99990+1")).toBe("number");
  expect(numbers()).toEqual(Array(20).fill(null));
  expect(steps()).toBe(before);
});

test("a series counts only the cues that can be renumbered", () => {
  const base = sampleProject([null]);
  const doc = {
    ...base,
    cues: Array.from({ length: 20 }, (_, index) => cue(base, `c${index}`, 10 + index, index % 2)),
  };
  act(() => {
    exitSolo();
    useDocument.getState().reset(doc, true);
    useDocument.getState().selectTrack(doc.tracks[0]?.id ?? null);
    useDocument.getState().setCueTypeLocked(doc.cueTypes[0]?.id ?? "", true);
    useDocument.getState().selectCues(doc.cues.map((c) => c.id));
  });
  expect(commitCell("c1", "number", "99990+1")).toBeNull();
  const open = numbers().filter((n) => n !== null);
  expect(open).toEqual(Array.from({ length: 10 }, (_, i) => String(99990 + i)));
});

test("a series that passes 99999 with a half step is refused", () => {
  const base = sampleProject([null]);
  const doc = { ...base, cues: [cue(base, "c0", 10, 0), cue(base, "c1", 20, 0)] };
  act(() => {
    exitSolo();
    useDocument.getState().reset(doc, true);
    useDocument.getState().selectTrack(doc.tracks[0]?.id ?? null);
  });
  expect(commitCell("c0", "number", "99999.5+0.5")).toBe("number");
  expect(numbers()).toEqual([null, null]);
});

test("a series that ends on 99999 is written", () => {
  loadTwenty();
  expect(commitCell("c0", "number", "99980+1")).toBeNull();
  expect(numbers()[0]).toBe("99980");
  expect(numbers()[19]).toBe("99999");
});

test("typing 10+1 with several rows selected renumbers the selection", () => {
  act(() => useDocument.getState().selectCues(["l3", "s1", "l1"]));
  expect(commitCell("s1", "number", "10+1")).toBeNull();
  expect(numbers()).toEqual(["10", "11", null, "12"]);
  act(() => useDocument.getState().selectCues(["l3"]));
  expect(commitCell("s1", "number", "5+5")).toBeNull();
  expect(byId("s1")?.number).toBe("5");
  expect(commitCell("s1", "number", "007.5")).toBeNull();
  expect(byId("s1")?.number).toBe("7.5");
});

test("a bad number or fade is refused and changes nothing", () => {
  const before = steps();
  expect(commitCell("l1", "number", "1.2.3")).toBe("number");
  expect(commitCell("l1", "fade", "fast")).toBe("fadeFormat");
  expect(commitCell("l1", "fade", "4000")).toBe("fadeRange");
  expect(steps()).toBe(before);
  expect(commitCell("l1", "fade", "1/2")).toBeNull();
  expect(byId("l1")).toMatchObject({ fadeUp: 1, fadeDown: 2, fadeToNext: false });
  expect(commitCell("l1", "fade", "+")).toBeNull();
  expect(byId("l1")).toMatchObject({ fadeUp: null, fadeDown: null, fadeToNext: true });
  expect(commitCell("l1", "label", "  Mở màn  ")).toBeNull();
  expect(commitCell("l1", "note", "Đèn sân khấu")).toBeNull();
  expect(byId("l1")).toMatchObject({ label: "Mở màn", note: "Đèn sân khấu" });
});

test("a cell of a locked type is refused", () => {
  const doc = useDocument.getState().document;
  act(() => useDocument.getState().setCueTypeLocked(doc.cueTypes[0]?.id ?? "", true));
  const before = steps();
  expect(commitCell("l1", "label", "Intro")).toBe("locked");
  expect(commitCell("l1", "number", "1+1")).toBe("locked");
  expect(steps()).toBe(before);
  expect(commitCell("s1", "label", "Go")).toBeNull();
});
