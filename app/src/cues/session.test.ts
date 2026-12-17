import { act } from "@testing-library/react";
import { beforeEach, expect, test } from "vitest";
import type { Cue, ProjectDocument } from "../backend/port";
import { useDocument } from "../document/store";
import { sampleProject } from "../test/app";
import { clearSolo, exitSolo, toggleSolo, useCueSession } from "./session";

function cue(doc: ProjectDocument, id: string, typeIndex: number): Cue {
  return {
    id,
    trackId: doc.tracks[0]?.id ?? "",
    frame: 10,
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

let doc: ProjectDocument;
const type = (index: number) => doc.cueTypes[index]?.id ?? "";
const selected = () => useDocument.getState().selectedCueIds;

beforeEach(() => {
  const base = sampleProject([null]);
  doc = { ...base, cues: [cue(base, "l1", 0), cue(base, "l2", 0), cue(base, "s1", 1)] };
  act(() => {
    exitSolo();
    useDocument.getState().reset(doc, true);
    useDocument.getState().selectTrack(doc.tracks[0]?.id ?? null);
    useDocument.getState().selectCues(["l1", "l2", "s1"], "l1");
  });
});

test("entering solo drops the cues of other types from the selection", () => {
  act(() => toggleSolo(type(1)));
  expect(selected()).toEqual(["s1"]);
  expect(useDocument.getState().cueAnchorId).toBeNull();
});

test("the anchor stays when its cue is still shown", () => {
  act(() => toggleSolo(type(0)));
  expect(selected()).toEqual(["l1", "l2"]);
  expect(useDocument.getState().cueAnchorId).toBe("l1");
});

test("removing a type from solo drops its cues; adding one keeps the rest", () => {
  act(() => {
    toggleSolo(type(0));
    toggleSolo(type(1));
    useDocument.getState().selectCues(["l1", "s1"], "s1");
  });
  expect(selected()).toEqual(["l1", "s1"]);
  act(() => toggleSolo(type(0)));
  expect(selected()).toEqual(["s1"]);
  act(() => clearSolo());
  expect(selected()).toEqual([]);
});

test("a selection made while in solo cannot hold cues of other types", () => {
  act(() => {
    toggleSolo(type(1));
    useDocument.getState().selectCues(["l1", "s1"]);
  });
  expect(selected()).toEqual(["s1"]);
});

test("solo leaves out types that no longer exist, and ends when none of its types are left", () => {
  const added = useDocument.getState().addCueType("Rigging") ?? "";
  act(() => toggleSolo(added));
  act(() => useDocument.getState().undo());
  expect(useCueSession.getState().solo).toBeNull();

  const again = useDocument.getState().addCueType("Rigging") ?? "";
  act(() => {
    toggleSolo(type(1));
    toggleSolo(again);
  });
  act(() => useDocument.getState().undo());
  expect(useCueSession.getState().solo).toEqual([type(1)]);
});
