import { act } from "@testing-library/react";
import { afterEach, beforeEach, expect, test } from "vitest";
import type { Cue, ProjectDocument } from "../backend/port";
import { useDocument } from "../document/store";
import { useSession } from "../project/session";
import { cueOf, openTrack, songProject } from "../test/cues";
import { createMockTransport } from "../transport/mock";
import { CUE_MIME, installCueClipboard } from "./clipboard";
import { useCueSession } from "./session";

const transport = createMockTransport(() => 0);
const SAMPLES_PER_FRAME = 1600;
let uninstall: () => void = () => {};

const store = () => useDocument.getState();
const cues = () => store().document.cues;

function fire(
  type: "copy" | "cut" | "paste" | "beforecopy" | "beforecut" | "beforepaste",
  data = new Map<string, string>(),
  target?: Element,
) {
  const event = new Event(type, { bubbles: true, cancelable: true });
  Object.defineProperty(event, "clipboardData", {
    value: {
      setData: (format: string, value: string) => data.set(format, value),
      getData: (format: string) => data.get(format) ?? "",
    },
  });
  act(() => {
    (target ?? document.body).dispatchEvent(event);
  });
  return { data, prevented: event.defaultPrevented };
}

async function open(build: (doc: ProjectDocument) => Cue[], tracks = 1) {
  const base = songProject(tracks);
  const doc = { ...base, cues: build(base) };
  await openTrack(doc, transport);
  return doc;
}

beforeEach(() => {
  transport.load(null);
  uninstall = installCueClipboard({ transport });
});

afterEach(() => {
  useCueSession.setState({ solo: null });
  uninstall();
  document.body.replaceChildren();
});

test("copy puts the selected cues on the clipboard and leaves them", async () => {
  await open((doc) => [
    cueOf(doc, "a", 30, 0, { label: "Go\tnow" }),
    cueOf(doc, "b", 40, 1),
    cueOf(doc, "c", 50, 1),
  ]);
  act(() => store().selectCues(["b", "a"]));
  const { data, prevented } = fire("copy");
  expect(prevented).toBe(true);
  expect(JSON.parse(data.get(CUE_MIME) ?? "").cues).toHaveLength(2);
  const lines = (data.get("text/plain") ?? "").split("\n");
  expect(lines).toHaveLength(2);
  expect(lines[0]?.split("\t")).toEqual(["song0", "00:00:01:00", "", "Lighting", "Go now", "", ""]);
  expect(cues()).toHaveLength(3);
});

test("cut removes them, except locked ones, and takes only what it removed", async () => {
  const doc = await open((doc) => [cueOf(doc, "a", 30, 0), cueOf(doc, "b", 40, 1)]);
  act(() => store().setCueTypeLocked(doc.cueTypes[1]?.id ?? "", true));
  act(() => store().selectCues(["a", "b"]));
  const { data } = fire("cut");
  expect(JSON.parse(data.get(CUE_MIME) ?? "").cues).toHaveLength(1);
  expect(cues().map((cue) => cue.id)).toEqual(["b"]);
});

test("paste lands the earliest cue on the playhead, on the selected track, and selects the pasted cues", async () => {
  const doc = await open((doc) => [cueOf(doc, "a", 30, 0), cueOf(doc, "b", 40, 1)], 2);
  act(() => store().selectCues(["a", "b"]));
  const { data } = fire("copy");
  act(() => store().selectTrack(doc.tracks[1]?.id ?? null));
  transport.seek(100 * SAMPLES_PER_FRAME);
  const { prevented } = fire("paste", data);
  expect(prevented).toBe(true);
  const pasted = cues().filter((cue) => cue.trackId === doc.tracks[1]?.id);
  expect(pasted.map((cue) => cue.frame)).toEqual([100, 110]);
  expect(store().selectedCueIds).toEqual(pasted.map((cue) => cue.id));
});

test("paste past the end of the track says how many were left out", async () => {
  await open((doc) => [cueOf(doc, "a", 30), cueOf(doc, "b", 100)]);
  act(() => store().selectCues(["a", "b"]));
  const { data } = fire("copy");
  transport.seek(1750 * SAMPLES_PER_FRAME);
  fire("paste", data);
  expect(cues().map((cue) => cue.frame)).toEqual([30, 100, 1750]);
  expect(useSession.getState().notice).toEqual({
    kind: "info",
    key: "cues.pasteSkipped",
    values: { count: 1 },
  });
});

test("a paste that adds nothing keeps the selection", async () => {
  await open((doc) => [cueOf(doc, "a", 30), cueOf(doc, "b", 40)]);
  act(() => store().selectCues(["a", "b"], "a"));
  const { data } = fire("copy");
  // The playhead is on the cues' own frames, so every pasted cue would stack on an old one.
  transport.seek(30 * SAMPLES_PER_FRAME);
  fire("paste", data);
  expect(cues()).toHaveLength(2);
  expect(store().selectedCueIds).toEqual(["a", "b"]);
});

test("a copy whose cue data was dropped still pastes from memory", async () => {
  await open((doc) => [cueOf(doc, "a", 30)]);
  act(() => store().selectCues(["a"]));
  const { data } = fire("copy");
  data.delete(CUE_MIME);
  transport.seek(200 * SAMPLES_PER_FRAME);
  fire("paste", data);
  expect(cues().map((cue) => cue.frame)).toEqual([30, 200]);
});

test("copy and paste in a text field are left to the text", async () => {
  await open((doc) => [cueOf(doc, "a", 30)]);
  act(() => store().selectCues(["a"]));
  const field = document.createElement("input");
  document.body.append(field);
  field.focus();
  const copied = fire("copy", new Map(), field);
  expect(copied.prevented).toBe(false);
  expect(copied.data.size).toBe(0);
  field.blur();
  const { data } = fire("copy");
  field.focus();
  expect(fire("paste", data, field).prevented).toBe(false);
  expect(cues()).toHaveLength(1);
});

const before = (type: "beforecopy" | "beforecut" | "beforepaste", target?: Element) =>
  fire(type, new Map(), target).prevented;

test("selected cues turn the menu's Copy, Cut and Paste on", async () => {
  await open((doc) => [cueOf(doc, "a", 30)]);
  act(() => store().selectCues(["a"]));
  expect(before("beforecopy")).toBe(true);
  expect(before("beforecut")).toBe(true);
  expect(before("beforepaste")).toBe(true);
  uninstall();
  expect(before("beforecopy")).toBe(false);
});

test("with no cue Copy and Cut stay off, with no track Paste does", async () => {
  await open((doc) => [cueOf(doc, "a", 30)]);
  act(() => store().selectCues([]));
  expect(before("beforecopy")).toBe(false);
  expect(before("beforecut")).toBe(false);
  expect(before("beforepaste")).toBe(true);
  act(() => store().selectTrack(null));
  expect(before("beforepaste")).toBe(false);
});

test("only locked cues turn Copy on, not Cut", async () => {
  const doc = await open((doc) => [cueOf(doc, "a", 30, 1)]);
  act(() => store().setCueTypeLocked(doc.cueTypes[1]?.id ?? "", true));
  act(() => store().selectCues(["a"]));
  expect(before("beforecopy")).toBe(true);
  expect(before("beforecut")).toBe(false);
});

test("a text field or a dialog keeps the menu's own Copy, Cut and Paste", async () => {
  await open((doc) => [cueOf(doc, "a", 30)]);
  act(() => store().selectCues(["a"]));
  const kinds = ["beforecopy", "beforecut", "beforepaste"] as const;
  const field = document.createElement("input");
  document.body.append(field);
  field.focus();
  for (const kind of kinds) expect(before(kind, field)).toBe(false);
  field.blur();
  const dialog = document.createElement("div");
  dialog.setAttribute("aria-modal", "true");
  document.body.append(dialog);
  for (const kind of kinds) expect(before(kind)).toBe(false);
  dialog.remove();
  for (const kind of kinds) expect(before(kind)).toBe(true);
});

test("with text selected outside a field the menu's Copy is its own, but a copy still takes the cues", async () => {
  await open((doc) => [cueOf(doc, "a", 30)]);
  act(() => store().selectCues(["a"]));
  const text = document.createElement("p");
  text.textContent = "some words";
  document.body.append(text);
  window.getSelection()?.selectAllChildren(text);
  expect(before("beforecopy", text)).toBe(false);
  expect(fire("copy", new Map(), text).data.has(CUE_MIME)).toBe(true);
  // Text outside a field is never cut or pasted over, so Cut and Paste stay the cues'.
  expect(before("beforecut", text)).toBe(true);
  expect(before("beforepaste", text)).toBe(true);
});

test("pasting text that is not cues does nothing", async () => {
  await open((doc) => [cueOf(doc, "a", 30)]);
  const text = fire("paste", new Map([["text/plain", "hello"]]));
  const junk = fire("paste", new Map([[CUE_MIME, '{"rate":"30","cues":[{"oops":1}]}']]));
  expect([text.prevented, junk.prevented]).toEqual([false, false]);
  expect(cues()).toHaveLength(1);
});

test("a clip the project file would refuse is not pasted", async () => {
  await open((doc) => [cueOf(doc, "a", 30)]);
  act(() => store().selectCues(["a"]));
  const { data } = fire("copy");
  const good = JSON.parse(data.get(CUE_MIME) ?? "");
  const spoiled = [
    (cue: Record<string, unknown>) => ({ ...cue, type: { ...(cue.type as object), color: "red" } }),
    (cue: Record<string, unknown>) => ({ ...cue, fadeUp: -1 }),
    (cue: Record<string, unknown>) => ({ ...cue, fadeDown: 3601 }),
    (cue: Record<string, unknown>) => ({ ...cue, number: "one" }),
  ];
  transport.seek(200 * SAMPLES_PER_FRAME);
  for (const spoil of spoiled) {
    const clip = { ...good, cues: good.cues.map(spoil) };
    // Plain text that matches nothing, so the remembered copy is not used instead.
    const pasted = fire(
      "paste",
      new Map([
        [CUE_MIME, JSON.stringify(clip)],
        ["text/plain", "x"],
      ]),
    );
    expect(pasted.prevented).toBe(false);
  }
  expect(cues()).toHaveLength(1);
  fire(
    "paste",
    new Map([
      [CUE_MIME, JSON.stringify(good)],
      ["text/plain", "x"],
    ]),
  );
  expect(cues()).toHaveLength(2);
});

test("a clip with an offset or a length past the limits is not pasted", async () => {
  await open((doc) => [cueOf(doc, "a", 30)]);
  act(() => store().selectCues(["a"]));
  const { data } = fire("copy");
  const good = JSON.parse(data.get(CUE_MIME) ?? "");
  const [first] = good.cues;
  const clips = [
    { ...good, cues: [{ ...first, offsetFrames: 1e300 }] },
    { ...good, cues: [{ ...first, offsetFrames: 24 * 3600 * 60 + 1 }] },
    { ...good, cues: Array.from({ length: 50_001 }, () => first) },
  ];
  for (const clip of clips) {
    const pasted = fire(
      "paste",
      new Map([
        [CUE_MIME, JSON.stringify(clip)],
        ["text/plain", "x"],
      ]),
    );
    expect(pasted.prevented).toBe(false);
  }
  expect(cues()).toHaveLength(1);
});

test("paste skips cues for hidden types and types left out of solo", async () => {
  const doc = await open((doc) => [cueOf(doc, "a", 30, 0), cueOf(doc, "b", 40, 1)]);
  act(() => store().selectCues(["a", "b"]));
  const { data } = fire("copy");
  act(() => useCueSession.setState({ solo: [doc.cueTypes[0]?.id ?? ""] }));
  transport.seek(200 * SAMPLES_PER_FRAME);
  fire("paste", data);
  expect(cues().map((cue) => cue.frame)).toEqual([30, 40, 200]);
  expect(useSession.getState().notice).toMatchObject({ values: { count: 1 } });
});

test("a paste whose cues the search hides clears the search, so they are seen as selected", async () => {
  await open((doc) => [cueOf(doc, "a", 30, 0, { label: "Go" }), cueOf(doc, "b", 40, 1)]);
  act(() => store().selectCues(["a", "b"]));
  const { data } = fire("copy");
  act(() => useCueSession.setState({ search: "go" }));
  transport.seek(100 * SAMPLES_PER_FRAME);
  fire("paste", data);
  expect(useCueSession.getState().search).toBeNull();
  expect(store().selectedCueIds).toHaveLength(2);
});

test("a paste whose cues all match keeps the search", async () => {
  await open((doc) => [cueOf(doc, "a", 30, 0, { label: "Go" })]);
  act(() => store().selectCues(["a"]));
  const { data } = fire("copy");
  act(() => useCueSession.setState({ search: "go" }));
  transport.seek(100 * SAMPLES_PER_FRAME);
  fire("paste", data);
  expect(useCueSession.getState().search).toBe("go");
  act(() => useCueSession.setState({ search: null }));
});
