import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { MemoryBackend } from "../backend/memory";
import type { Cue, ProjectDocument } from "../backend/port";
import { beginEdit, useCueSession } from "../cues/session";
import { useDocument } from "../document/store";
import { useSession } from "../project/session";
import { boot } from "../services";
import { updateSection } from "../settings/store";
import { resetShowMode, setShowMode } from "../show/showMode";
import { sampleProject } from "../test/app";
import { pinLines, recordCanvas } from "../test/canvas";
import { Wave } from "../test/cueLayer";
import { createMockTransport } from "../transport/mock";
import type { View } from "./geometry";

// 48 kHz, 30 fps, 480 samples per pixel: one frame is 10/3 px, and 10 px is 3 frames.
const view: View = { startSample: 0, samplesPerPixel: 480, widthPx: 800 };

afterEach(() => vi.restoreAllMocks());

function withCues(base: ProjectDocument, cues: [id: string, frame: number, type?: number][]) {
  const list: Cue[] = cues.map(([id, frame, type = 0]) => ({
    id,
    trackId: base.tracks[0]?.id ?? "",
    frame,
    typeId: base.cueTypes[type]?.id ?? "",
    label: "",
    number: null,
    fadeUp: null,
    fadeDown: null,
    fadeToNext: false,
    note: "",
    trigger: null,
    osc: "",
    command: "",
  }));
  return { ...base, cues: list };
}

async function showLayer(cues: [string, number, number?][], shown: View = view, pixelRatio = 1) {
  shownView = shown;
  await boot(new MemoryBackend(), "en");
  const doc = withCues(sampleProject(["/music/song.wav"]), cues);
  const track = doc.tracks[0];
  if (!track) throw new Error("no track");
  act(() => {
    useDocument.getState().reset(doc, true);
    useDocument.getState().selectTrack(track.id);
  });
  const onSeek = vi.fn();
  const onMiss = vi.fn();
  const transport = createMockTransport(() => 0);
  const drawn = recordCanvas(".cue-canvas");
  render(
    <Wave
      onMiss={onMiss}
      pixelRatio={pixelRatio}
      view={shown}
      track={track}
      sampleRate={48000}
      maxFrame={1799}
      playhead={() => 4800}
      onSeek={onSeek}
      onEdit={(id) => beginEdit(id, "label", { transport })}
    />,
  );
  return { doc, onSeek, onMiss, drawn };
}

const wave = () => screen.getByTestId("wave");
let shownView = view;
/** Where a cue's pin is drawn, in the view the layer shows. */
function pinX(id: string) {
  const cue = useDocument.getState().document.cues.find((one) => one.id === id);
  if (!cue) throw new Error(`no cue ${id}`);
  return (cue.frame * 1600 - shownView.startSample) / shownView.samplesPerPixel;
}
const frames = () =>
  Object.fromEntries(useDocument.getState().document.cues.map((cue) => [cue.id, cue.frame]));
const selected = () => useDocument.getState().selectedCueIds;
const steps = () => useDocument.getState().history.past.length;

/** Presses `id`'s pin and moves the pointer as from `fromX` to `toX`. */
function drag(
  id: string,
  fromX: number,
  toX: number,
  init: { altKey?: boolean; ctrlKey?: boolean; shiftKey?: boolean } = {},
) {
  const at = pinX(id);
  fireEvent.pointerDown(wave(), { button: 0, clientX: at, ...init });
  fireEvent.pointerMove(window, { clientX: at + toX - fromX, ...init });
  fireEvent.pointerUp(window, { clientX: at + toX - fromX, ...init });
}

const click = (id: string, init: { ctrlKey?: boolean; shiftKey?: boolean } = {}) =>
  drag(id, 50, 50, init);

test("pins are drawn on a canvas that screen readers skip: the cue list names the cues", async () => {
  const { drawn } = await showLayer([["a", 30]]);
  expect(pinLines(drawn).map((line) => line.x)).toEqual([100]);
  expect(document.querySelector(".cue-layer")?.getAttribute("aria-hidden")).toBe("true");
  expect(screen.queryAllByRole("button")).toEqual([]);
});

test("a press between pins is left to the waveform", async () => {
  const { onMiss } = await showLayer([
    ["a", 30],
    ["b", 60],
  ]);
  fireEvent.pointerDown(wave(), { button: 0, clientX: 150 });
  expect(onMiss).toHaveBeenCalledTimes(1);
  expect(selected()).toEqual([]);
  fireEvent.pointerDown(wave(), { button: 0, clientX: 103 });
  fireEvent.pointerUp(window, { clientX: 103 });
  expect(onMiss).toHaveBeenCalledTimes(1);
  expect(selected()).toEqual(["a"]);
});

test("where pins overlap a press takes the one on top: the selected, else the later", async () => {
  // 100 px and 103.3 px: each is under the other's 11 px strip.
  await showLayer([
    ["a", 30],
    ["b", 31],
  ]);
  drag("a", 0, 0);
  expect(selected()).toEqual(["b"]);
  act(() => useDocument.getState().selectCues(["a"], "a"));
  fireEvent.pointerDown(wave(), { button: 0, clientX: 102, ctrlKey: true });
  fireEvent.pointerUp(window, { clientX: 102, ctrlKey: true });
  expect(selected()).toEqual([]);
});

test("the pointer shows a drag over a pin, an arrow over a locked one, and nothing between", async () => {
  const { doc } = await showLayer([
    ["a", 30],
    ["b", 60, 1],
  ]);
  act(() => useDocument.getState().setCueTypeLocked(doc.cueTypes[1]?.id ?? "", true));
  const cursorAt = (clientX: number) => {
    fireEvent.pointerMove(wave(), { clientX, buttons: 0 });
    return wave().style.cursor;
  };
  expect(cursorAt(100)).toBe("ew-resize");
  expect(cursorAt(200)).toBe("default");
  expect(cursorAt(150)).toBe("");
});

test("a pin is found where it is drawn, on the screen's device pixels", async () => {
  const cursorAt = (clientX: number) => {
    fireEvent.pointerMove(wave(), { clientX, buttons: 0 });
    return wave().style.cursor;
  };
  // Frame 31 is at 103.33 px: drawn at 103, its strip runs from 98 to 109.
  await showLayer([["a", 31]]);
  expect(cursorAt(98.1)).toBe("ew-resize");
  expect(cursorAt(109.1)).toBe("");
  cleanup();
  // Two device pixels a CSS pixel: drawn at 103.5, from 98.5 to 109.5.
  await showLayer([["a", 31]], view, 2);
  expect(cursorAt(98.1)).toBe("");
  expect(cursorAt(109.1)).toBe("ew-resize");
});

test("the pointer follows a pin that goes from under it, without the mouse moving", async () => {
  await showLayer([
    ["a", 30],
    ["b", 60],
  ]);
  fireEvent.pointerMove(wave(), { clientX: 100, buttons: 0 });
  expect(wave().style.cursor).toBe("ew-resize");
  act(() => useDocument.getState().removeCues(["a"]));
  expect(wave().style.cursor).toBe("");
  act(() => useDocument.getState().undo());
  expect(wave().style.cursor).toBe("ew-resize");
  // Off the waveform the pointer is forgotten: a pin coming back under that spot changes nothing.
  fireEvent.pointerLeave(wave());
  act(() => useDocument.getState().removeCues(["a"]));
  act(() => useDocument.getState().undo());
  expect(wave().style.cursor).toBe("");
});

test("after a drop the pointer shows what is under it, where the pin stopped short of it", async () => {
  // Frame 1600 is at 0 px, the track's last frame 1799 at 663 px; b at 1790 is 633 px in.
  await showLayer([["b", 1790]], { ...view, startSample: 1600 * 1600 });
  fireEvent.pointerMove(wave(), { clientX: 634, buttons: 0 });
  fireEvent.pointerDown(wave(), { button: 0, clientX: 634 });
  fireEvent.pointerMove(wave(), { clientX: 750, buttons: 1 });
  expect(wave().style.cursor).toBe("ew-resize");
  fireEvent.pointerUp(window, { clientX: 750 });
  expect(frames()).toEqual({ b: 1799 });
  expect(wave().style.cursor).toBe("");
});

test("a type's new colour draws its pins again at once", async () => {
  const { doc, drawn } = await showLayer([["a", 30]]);
  const type = doc.cueTypes[0]?.id ?? "";
  act(() => useDocument.getState().setCueTypeColor(type, "#123456"));
  expect(pinLines(drawn)).toEqual([{ x: 100, width: 1, fill: "#123456" }]);
});

test("clicking a marker selects it; Mod-click toggles; Shift-click takes the range", async () => {
  await showLayer([
    ["a", 30],
    ["b", 60],
    ["c", 90],
    ["d", 120],
  ]);
  click("b");
  expect(selected()).toEqual(["b"]);
  click("d", { ctrlKey: true });
  expect(selected()).toEqual(["b", "d"]);
  click("b", { ctrlKey: true });
  expect(selected()).toEqual(["d"]);
  click("a", { shiftKey: true });
  expect(selected()).toEqual(["a", "b", "c", "d"]);
  click("c");
  expect(selected()).toEqual(["c"]);
});

test("dragging a marker moves every selected cue by the same frames, as one undo step", async () => {
  await showLayer([
    ["a", 30],
    ["b", 60],
    ["c", 90],
  ]);
  act(() => useDocument.getState().selectCues(["a", "b"], "a"));
  const before = steps();
  drag("b", 200, 210);
  expect(frames()).toEqual({ a: 33, b: 63, c: 90 });
  expect(selected()).toEqual(["a", "b"]);
  expect(steps()).toBe(before + 1);
  drag("c", 300, 290);
  expect(frames()).toEqual({ a: 33, b: 63, c: 87 });
  expect(selected()).toEqual(["c"]);
});

test("while dragging only the layer moves; the document changes on release", async () => {
  const { drawn } = await showLayer([["a", 30]]);
  fireEvent.pointerDown(wave(), { button: 0, clientX: 100 });
  fireEvent.pointerMove(window, { clientX: 110 });
  expect(frames()).toEqual({ a: 30 });
  expect(pinLines(drawn).map((line) => line.x)).toEqual([110]);
  fireEvent.pointerUp(window, { clientX: 110 });
  expect(frames()).toEqual({ a: 33 });
});

test("a drag stops at the ends of the track", async () => {
  await showLayer([
    ["a", 5],
    ["b", 1795],
  ]);
  act(() => useDocument.getState().selectCues(["a", "b"], "a"));
  drag("a", 100, 200);
  expect(frames()).toEqual({ a: 9, b: 1799 });
  drag("a", 200, 0);
  expect(frames()).toEqual({ a: 0, b: 1790 });
});

test("Alt-drag leaves the originals and selects the copies", async () => {
  await showLayer([
    ["a", 30],
    ["b", 60],
  ]);
  act(() => useDocument.getState().selectCues(["a", "b"], "a"));
  const before = steps();
  drag("a", 100, 130, { altKey: true });
  const cues = useDocument.getState().document.cues;
  expect(cues.map((cue) => cue.frame)).toEqual([30, 60, 39, 69]);
  expect(selected()).toEqual(cues.slice(2).map((cue) => cue.id));
  expect(steps()).toBe(before + 1);
});

test("an Alt-drag whose copies all land on cues of their type changes nothing and keeps the selection", async () => {
  await showLayer([
    ["a", 30],
    ["b", 39],
  ]);
  act(() => useDocument.getState().selectCues(["a"], "a"));
  const before = steps();
  drag("a", 100, 130, { altKey: true });
  expect(frames()).toEqual({ a: 30, b: 39 });
  expect(selected()).toEqual(["a"]);
  expect(useSession.getState().notice).toMatchObject({ values: { count: 1 } });
  expect(steps()).toBe(before);
});

test("an Alt-drag draws only the copies that land, and says how many did not", async () => {
  const { drawn } = await showLayer([
    ["a", 30],
    ["b", 39],
  ]);
  act(() => useDocument.getState().selectCues(["a", "b"], "a"));
  fireEvent.pointerDown(wave(), { button: 0, clientX: 100, altKey: true });
  fireEvent.pointerMove(window, { clientX: 130, altKey: true });
  // Copies would be at 39, on b, and at 48.
  expect(pinLines(drawn).map((line) => line.x)).toEqual([100, 130, 160]);
  expect(useSession.getState().notice).toBeNull();
  fireEvent.pointerUp(window, { clientX: 130, altKey: true });
  expect(useDocument.getState().document.cues.map((cue) => cue.frame)).toEqual([30, 39, 48]);
  expect(useSession.getState().notice).toEqual({
    kind: "info",
    key: "cues.pasteSkipped",
    values: { count: 1 },
  });
});

test("a locked cue's marker cannot be dragged", async () => {
  const { doc } = await showLayer([
    ["a", 30],
    ["b", 60, 1],
  ]);
  act(() => useDocument.getState().setCueTypeLocked(doc.cueTypes[1]?.id ?? "", true));
  const before = steps();
  drag("b", 200, 250);
  expect(frames()).toEqual({ a: 30, b: 60 });
  expect(steps()).toBe(before);
});

test("the playhead follows a drag only when the setting is on; Ctrl swaps it", async () => {
  const { onSeek } = await showLayer([["a", 30]]);
  drag("a", 100, 110);
  expect(onSeek).toHaveBeenLastCalledWith(33 * 1600);
  onSeek.mockClear();
  drag("a", 110, 120, { ctrlKey: true });
  expect(onSeek).not.toHaveBeenCalled();
  await updateSection("cues", { playheadFollowsDrag: false });
  drag("a", 120, 130);
  expect(onSeek).not.toHaveBeenCalled();
  drag("a", 130, 140, { ctrlKey: true });
  expect(onSeek).toHaveBeenLastCalledWith(42 * 1600);
});

test("double-clicking a marker opens its label for editing", async () => {
  await showLayer([["a", 30]]);
  fireEvent.doubleClick(wave(), { clientX: pinX("a") });
  expect(useCueSession.getState().editing).toEqual({ cueId: "a", cell: "label" });
});

test("double-clicking a locked cue's marker opens nothing", async () => {
  const { doc } = await showLayer([["a", 30]]);
  act(() => useDocument.getState().setCueTypeLocked(doc.cueTypes[0]?.id ?? "", true));
  fireEvent.doubleClick(wave(), { clientX: pinX("a") });
  expect(useCueSession.getState().editing).toBeNull();
});

test("a drag the system cancels moves nothing", async () => {
  await showLayer([["a", 30]]);
  fireEvent.pointerDown(wave(), { button: 0, clientX: 100 });
  fireEvent.pointerMove(window, { clientX: 130 });
  fireEvent.pointerCancel(window, { clientX: 130 });
  expect(frames()).toEqual({ a: 30 });
});

test("a cancelled drag puts back the playhead it moved", async () => {
  const { onSeek } = await showLayer([["a", 30]]);
  fireEvent.pointerDown(wave(), { button: 0, clientX: 100 });
  fireEvent.pointerMove(window, { clientX: 130 });
  expect(onSeek).toHaveBeenLastCalledWith(39 * 1600);
  fireEvent.pointerCancel(window, { clientX: 130 });
  expect(onSeek).toHaveBeenLastCalledWith(4800);
});

test("a cancelled drag leaves alone a playhead it did not move", async () => {
  const { onSeek } = await showLayer([["a", 30]]);
  await updateSection("cues", { playheadFollowsDrag: false });
  fireEvent.pointerDown(wave(), { button: 0, clientX: 100 });
  fireEvent.pointerMove(window, { clientX: 130 });
  fireEvent.pointerCancel(window, { clientX: 130 });
  expect(onSeek).not.toHaveBeenCalled();
});

test("a finished drag keeps the playhead where the cue went", async () => {
  const { onSeek } = await showLayer([["a", 30]]);
  drag("a", 100, 130);
  expect(onSeek).toHaveBeenCalledTimes(1);
  expect(onSeek).toHaveBeenLastCalledWith(39 * 1600);
});

test("a click that does not move is not an undo step", async () => {
  await showLayer([["a", 30]]);
  const before = steps();
  click("a");
  drag("a", 100, 101);
  expect(steps()).toBe(before);
  expect(frames()).toEqual({ a: 30 });
});

test("a drag stops where a follow-on cue of the held one reaches the end of the track", async () => {
  // b follows a 2 s (60 frames) later; the track ends at frame 1799.
  // The view starts at frame 1600, so a is 333 px in.
  await showLayer(
    [
      ["a", 1700],
      ["b", 1760],
    ],
    { ...view, startSample: 1600 * 1600 },
  );
  act(() => useDocument.getState().setCueTrigger(["b"], "withPrevious"));
  // 300 px is 90 frames: a alone could go to 1790, but b stops at 1799.
  drag("a", 333, 633);
  expect(frames()).toEqual({ a: 1739, b: 1799 });
});

test("in show mode a marker can be selected but not dragged, copied or edited", async () => {
  await showLayer([
    ["a", 30],
    ["b", 60],
  ]);
  await act(() => setShowMode(true));
  const before = steps();
  drag("b", 200, 210);
  drag("b", 200, 210, { altKey: true });
  expect(frames()).toEqual({ a: 30, b: 60 });
  expect(steps()).toBe(before);
  expect(selected()).toEqual(["b"]);
  fireEvent.doubleClick(wave(), { clientX: pinX("a") });
  expect(useCueSession.getState().editing).toBeNull();
  act(() => resetShowMode());
});
