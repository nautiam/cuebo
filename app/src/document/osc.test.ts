import { act } from "@testing-library/react";
import { beforeEach, expect, test } from "vitest";
import { MemoryBackend } from "../backend/memory";
import { readClip as readClipText } from "../cues/clipboard";
import { sampleProject } from "../test/app";
import { cueOf } from "../test/cues";
import { type CueClip, clipFromCues, pasteClip, setCueOsc as setOsc } from "./cues";
import { newProject } from "./defaults";
import type { ProjectDocument } from "./model";
import { useDocument } from "./store";

function project(): ProjectDocument {
  const base = sampleProject(["/m/a.wav"]);
  return { ...base, cues: [cueOf(base, "c1", 30), cueOf(base, "c2", 90, 1)] };
}

const store = () => useDocument.getState();
const cue = (id: string) => store().document.cues.find((one) => one.id === id);

beforeEach(() => {
  act(() => store().reset(project(), true));
});

test("a new cue and a new cue type have no OSC and no command", () => {
  const added = store().addCues([
    {
      trackId: store().document.tracks[0]?.id ?? "",
      typeId: store().document.cueTypes[0]?.id ?? "",
      frame: 5,
    },
  ]);
  expect(cue(added[0] ?? "")).toMatchObject({ osc: "", command: "" });
  const id = store().addCueType("Lasers");
  expect(store().document.cueTypes.find((type) => type.id === id)?.osc).toBe("");
  expect(newProject(() => "x").cueTypes.every((type) => type.osc === "")).toBe(true);
});

test("setCueOsc, setCueCommand and setCueTypeOsc each make one step that undo takes back", () => {
  const typeId = store().document.cueTypes[0]?.id ?? "";
  store().setCueOsc("c1", '/cue/1/start "x"');
  expect(cue("c1")?.osc).toBe('/cue/1/start "x"');
  expect(store().history.past).toHaveLength(1);
  store().undo();
  expect(cue("c1")?.osc).toBe("");

  store().setCueCommand("c1", "go 5");
  expect(cue("c1")?.command).toBe("go 5");
  store().undo();
  expect(cue("c1")?.command).toBe("");

  store().setCueTypeOsc(typeId, "/type 1");
  expect(store().document.cueTypes.find((type) => type.id === typeId)?.osc).toBe("/type 1");
  store().undo();
  expect(store().document.cueTypes.find((type) => type.id === typeId)?.osc).toBe("");
  store().redo();
  expect(store().document.cueTypes.find((type) => type.id === typeId)?.osc).toBe("/type 1");
});

test("the same text is not a step", () => {
  store().setCueOsc("c1", "/a");
  const steps = store().history.past.length;
  store().setCueOsc("c1", "/a");
  store().setCueCommand("c1", "");
  expect(store().history.past).toHaveLength(steps);
});

test("a text of more than 512 characters is refused, not cut", () => {
  store().setCueOsc("c1", "/a");
  const steps = store().history.past.length;
  store().setCueOsc("c1", `/a ${"x".repeat(600)}`);
  store().setCueCommand("c1", "x".repeat(513));
  store().setCueTypeOsc(store().document.cueTypes[0]?.id ?? "", "x".repeat(513));
  expect(cue("c1")?.osc).toBe("/a");
  expect(cue("c1")?.command).toBe("");
  expect(store().history.past).toHaveLength(steps);
  // Exactly 512 is accepted, counted in characters.
  store().setCueOsc("c1", "😀".repeat(512));
  expect(cue("c1")?.osc).toBe("😀".repeat(512));
});

test("a locked type protects the OSC and the command of its cues", () => {
  const typeId = store().document.cueTypes[0]?.id ?? "";
  store().setCueTypeLocked(typeId, true);
  store().setCueOsc("c1", "/a");
  store().setCueCommand("c1", "x");
  expect(cue("c1")).toMatchObject({ osc: "", command: "" });
  // The type's own message is not one of its cues.
  store().setCueTypeOsc(typeId, "/type");
  expect(store().document.cueTypes[0]?.osc).toBe("/type");
});

test("copying, pasting and duplicating cues keep the OSC and the command", () => {
  store().setCueOsc("c1", '/go "a b"');
  store().setCueCommand("c1", "go 5");
  const copies = store().copyCues(["c1"], 10, null);
  expect(cue(copies[0] ?? "")).toMatchObject({ osc: '/go "a b"', command: "go 5" });

  const clip = store().copyClip(["c1"]) as CueClip;
  expect(clip.cues[0]).toMatchObject({ osc: '/go "a b"', command: "go 5" });
  const trackId = store().document.tracks[0]?.id ?? "";
  const pasted = store().pasteClip(clip, trackId, 200, null);
  expect(cue(pasted.ids[0] ?? "")).toMatchObject({ osc: '/go "a b"', command: "go 5" });
});

test("a copied cue travels as text with them, and a clip from before has none", () => {
  const doc = project();
  const withOsc = { ...doc, cues: doc.cues.map((one) => ({ ...one, osc: "/a 1", command: "c" })) };
  const clip = clipFromCues(withOsc, ["c1"]) as CueClip;
  expect(readClipText(JSON.stringify(clip))?.cues[0]).toMatchObject({ osc: "/a 1", command: "c" });
  const old = JSON.parse(JSON.stringify(clip));
  delete old.cues[0].osc;
  delete old.cues[0].command;
  expect(readClipText(JSON.stringify(old))?.cues[0]).toMatchObject({ osc: "", command: "" });
  // A clip from another program is not believed.
  const long = JSON.parse(JSON.stringify(clip));
  long.cues[0].osc = "x".repeat(513);
  expect(readClipText(JSON.stringify(long))).toBeNull();
  const wrong = JSON.parse(JSON.stringify(clip));
  wrong.cues[0].command = 5;
  expect(readClipText(JSON.stringify(wrong))).toBeNull();
});

test("a type made while pasting has no OSC", () => {
  const doc = project();
  const clip = clipFromCues(doc, ["c1"]) as CueClip;
  clip.cues[0] = {
    ...(clip.cues[0] as CueClip["cues"][number]),
    type: { name: "Fog", color: "#123456" },
  };
  let n = 0;
  const result = pasteClip(doc, clip, doc.tracks[0]?.id ?? "", 0, null, () => `n${++n}`);
  expect(result.doc.cueTypes.find((type) => type.name === "Fog")?.osc).toBe("");
});

test("a file from before the fields opens with empty ones", async () => {
  const backend = new MemoryBackend();
  const doc = project() as unknown as {
    cues: Record<string, unknown>[];
    cueTypes: Record<string, unknown>[];
  };
  for (const one of doc.cues) {
    delete one.osc;
    delete one.command;
  }
  for (const type of doc.cueTypes) delete type.osc;
  backend.seedProject("/old.cuebo", doc as unknown as ProjectDocument);
  const opened = await backend.openProject("/old.cuebo");
  expect(opened.project.cues.every((one) => one.osc === "" && one.command === "")).toBe(true);
  expect(opened.project.cueTypes.every((type) => type.osc === "")).toBe(true);
  // A document that did not come through the backend is made whole by reset.
  act(() => store().reset(doc as unknown as ProjectDocument, true));
  expect(cue("c1")).toMatchObject({ osc: "", command: "" });
  expect(store().document.cueTypes.every((type) => type.osc === "")).toBe(true);
});

test("setCueOsc on a missing cue changes nothing", () => {
  const doc = project();
  expect(setOsc(doc, "nobody", "/a")).toBe(doc);
});
