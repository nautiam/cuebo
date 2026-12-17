import { expect, test } from "vitest";
import {
  addCueType,
  addTemplateTypes,
  CUE_TYPE_NAME_MAX,
  checkCueTypeName,
  moveCueType,
  nextCueTypeColor,
  removeCueType,
  renameCueType,
  setCueTypeColor,
  setCueTypeLocked,
} from "./cueTypes";
import { CUE_TYPE_COLORS, newProject } from "./defaults";
import type { Cue, ProjectDocument } from "./model";
import { setCueTypeShown } from "./visibility";

function ids() {
  let n = 0;
  return () => `id${++n}`;
}

function project(): ProjectDocument {
  return newProject(ids());
}

function cue(id: string, typeId: string): Cue {
  return {
    id,
    trackId: "t",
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

test("a new type takes the first colour no type uses", () => {
  const doc = project();
  expect(nextCueTypeColor(doc)).toBe(CUE_TYPE_COLORS[7]);
  const next = addCueType(doc, "  Lasers ", ids());
  expect(next.cueTypes.at(-1)).toEqual({
    id: "id1",
    name: "Lasers",
    color: CUE_TYPE_COLORS[7],
    hidden: false,
    locked: false,
    osc: "",
  });
  expect(nextCueTypeColor(next)).toBe(CUE_TYPE_COLORS[8]);
});

test("when every colour is in use the colours come round again", () => {
  let doc = project();
  doc = addCueType(doc, "A", ids());
  doc = addCueType(doc, "B", () => "b");
  expect(nextCueTypeColor(doc)).toBe(CUE_TYPE_COLORS[0]);
});

test("a type name is trimmed and must be new, whatever the case", () => {
  const doc = project();
  const lighting = doc.cueTypes[0]?.id ?? "";
  expect(checkCueTypeName(doc, "")).toBe("empty");
  expect(checkCueTypeName(doc, "   ")).toBe("empty");
  expect(checkCueTypeName(doc, "x".repeat(CUE_TYPE_NAME_MAX))).toBeNull();
  expect(checkCueTypeName(doc, "x".repeat(CUE_TYPE_NAME_MAX + 1))).toBe("tooLong");
  expect(checkCueTypeName(doc, " lighting ")).toBe("duplicate");
  expect(checkCueTypeName(doc, "LIGHTING", lighting)).toBeNull();
  expect(checkCueTypeName(doc, "Lasers")).toBeNull();
});

test("a refused name changes nothing", () => {
  const doc = project();
  const sound = doc.cueTypes[1]?.id ?? "";
  expect(addCueType(doc, "sound", ids())).toBe(doc);
  expect(renameCueType(doc, sound, "Lighting")).toBe(doc);
  expect(renameCueType(doc, sound, " Audio ").cueTypes[1]?.name).toBe("Audio");
});

test("removing a type removes its cues and nothing else", () => {
  const base = project();
  const [lighting, sound] = base.cueTypes.map((type) => type.id);
  const doc = { ...base, cues: [cue("a", lighting ?? ""), cue("b", sound ?? "")] };
  const next = removeCueType(doc, lighting ?? "");
  expect(next.cueTypes.map((type) => type.name)).not.toContain("Lighting");
  expect(next.cueTypes).toHaveLength(6);
  expect(next.cues.map((c) => c.id)).toEqual(["b"]);
  expect(next.tracks).toBe(doc.tracks);
  expect(removeCueType(doc, "nope")).toBe(doc);
});

test("a locked type cannot be removed", () => {
  const base = project();
  const [lighting] = base.cueTypes.map((type) => type.id);
  const doc = setCueTypeLocked({ ...base, cues: [cue("a", lighting ?? "")] }, lighting ?? "", true);
  expect(removeCueType(doc, lighting ?? "")).toBe(doc);
});

test("hiding or locking a type changes only that flag", () => {
  const doc: ProjectDocument = { ...project(), cueTypeVisibility: "project" };
  const id = doc.cueTypes[2]?.id ?? "";
  const hidden = setCueTypeShown(doc, null, id, false);
  expect(hidden.cueTypes[2]).toEqual({ ...doc.cueTypes[2], hidden: true });
  const locked = setCueTypeLocked(doc, id, true);
  expect(locked.cueTypes[2]).toEqual({ ...doc.cueTypes[2], locked: true });
  expect(setCueTypeShown(doc, null, id, true)).toBe(doc);
  expect(setCueTypeColor(doc, id, "#123456").cueTypes[2]?.color).toBe("#123456");
});

test("moving a type changes only the order", () => {
  const doc = project();
  const names = (d: ProjectDocument) => d.cueTypes.map((type) => type.name);
  const pyro = doc.cueTypes[3]?.id ?? "";
  expect(names(moveCueType(doc, pyro, 0))).toEqual([
    "Pyro",
    "Lighting",
    "Sound",
    "Video",
    "Choreo",
    "Notes",
    "Standby",
  ]);
  expect(names(moveCueType(doc, pyro, 99)).at(-1)).toBe("Pyro");
  expect(moveCueType(doc, pyro, 3)).toBe(doc);
});

test("template types are appended, and a name already there is skipped", () => {
  const doc = project();
  const result = addTemplateTypes(
    doc,
    [
      { name: "lighting", color: "#000000" },
      { name: "Lasers", color: "#00FF00" },
      { name: "LASERS", color: "#FF0000" },
      { name: "", color: "#FF0000" },
    ],
    ids(),
  );
  expect(result.added).toBe(1);
  expect(result.doc.cueTypes).toHaveLength(8);
  expect(result.doc.cueTypes.at(-1)).toEqual({
    id: "id1",
    name: "Lasers",
    color: "#00FF00",
    hidden: false,
    locked: false,
    osc: "",
  });
  const none = addTemplateTypes(doc, [{ name: "Sound", color: "#000000" }], ids());
  expect(none).toEqual({ doc, added: 0 });
  expect(none.doc).toBe(doc);
});
