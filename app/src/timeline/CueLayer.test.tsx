import { act, fireEvent, render, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { MemoryBackend } from "../backend/memory";
import type { Cue, ProjectDocument } from "../backend/port";
import { beginEdit, useCueSession } from "../cues/session";
import { useDocument } from "../document/store";
import { boot } from "../services";
import { updateSection } from "../settings/store";
import { resetShowMode, setShowMode } from "../show/showMode";
import { sampleProject } from "../test/app";
import { createMockTransport } from "../transport/mock";
import { CueLayer } from "./CueLayer";
import type { View } from "./geometry";

// 48 kHz, 30 fps, 480 samples per pixel: one frame is 10/3 px, and 10 px is 3 frames.
const view: View = { startSample: 0, samplesPerPixel: 480, widthPx: 800 };

function withCues(base: ProjectDocument, cues: [id: string, frame: number, type?: number][]) {
  const list: Cue[] = cues.map(([id, frame, type = 0]) => ({
    id,
    trackId: base.tracks[0]?.id ?? "",
    frame,
    typeId: base.cueTypes[type]?.id ?? "",
    label: id === "a" ? "Intro" : "",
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

async function showLayer(cues: [string, number, number?][], shown: View = view) {
  await boot(new MemoryBackend(), "en");
  const doc = withCues(sampleProject(["/music/song.wav"]), cues);
  const track = doc.tracks[0];
  if (!track) throw new Error("no track");
  act(() => {
    useDocument.getState().reset(doc, true);
    useDocument.getState().selectTrack(track.id);
  });
  const onSeek = vi.fn();
  const transport = createMockTransport(() => 0);
  render(
    <CueLayer
      view={shown}
      track={track}
      sampleRate={48000}
      maxFrame={1799}
      playhead={() => 4800}
      onSeek={onSeek}
      onEdit={(id) => beginEdit(id, "label", { transport })}
    />,
  );
  return { doc, onSeek };
}

const marker = (id: string) =>
  document.querySelector<HTMLElement>(`[data-cue-id="${id}"]`) as HTMLElement;
const frames = () =>
  Object.fromEntries(useDocument.getState().document.cues.map((cue) => [cue.id, cue.frame]));
const selected = () => useDocument.getState().selectedCueIds;
const steps = () => useDocument.getState().history.past.length;

function drag(
  id: string,
  fromX: number,
  toX: number,
  init: { altKey?: boolean; ctrlKey?: boolean } = {},
) {
  fireEvent.pointerDown(marker(id), { button: 0, clientX: fromX, ...init });
  fireEvent.pointerMove(window, { clientX: toX, ...init });
  fireEvent.pointerUp(window, { clientX: toX, ...init });
}

const click = (id: string, init: { ctrlKey?: boolean; shiftKey?: boolean } = {}) =>
  drag(id, 50, 50, init);

test("markers are named by timecode, type and label", async () => {
  await showLayer([["a", 30]]);
  expect(screen.getByRole("button", { name: "00:00:01:00 Lighting Intro" })).toBe(marker("a"));
  expect(marker("a").style.transform).toBe("translateX(100px)");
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
  expect(marker("c").getAttribute("aria-pressed")).toBe("true");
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
  await showLayer([["a", 30]]);
  fireEvent.pointerDown(marker("a"), { button: 0, clientX: 100 });
  fireEvent.pointerMove(window, { clientX: 110 });
  expect(frames()).toEqual({ a: 30 });
  expect(marker("a").style.transform).toBe("translateX(110px)");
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
  expect(marker("b").dataset.locked).toBe("true");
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
  fireEvent.doubleClick(marker("a"));
  expect(useCueSession.getState().editing).toEqual({ cueId: "a", cell: "label" });
});

test("double-clicking a locked cue's marker opens nothing", async () => {
  const { doc } = await showLayer([["a", 30]]);
  act(() => useDocument.getState().setCueTypeLocked(doc.cueTypes[0]?.id ?? "", true));
  fireEvent.doubleClick(marker("a"));
  expect(useCueSession.getState().editing).toBeNull();
});

test("a drag the system cancels moves nothing", async () => {
  await showLayer([["a", 30]]);
  fireEvent.pointerDown(marker("a"), { button: 0, clientX: 100 });
  fireEvent.pointerMove(window, { clientX: 130 });
  fireEvent.pointerCancel(window, { clientX: 130 });
  expect(frames()).toEqual({ a: 30 });
});

test("a cancelled drag puts back the playhead it moved", async () => {
  const { onSeek } = await showLayer([["a", 30]]);
  fireEvent.pointerDown(marker("a"), { button: 0, clientX: 100 });
  fireEvent.pointerMove(window, { clientX: 130 });
  expect(onSeek).toHaveBeenLastCalledWith(39 * 1600);
  fireEvent.pointerCancel(window, { clientX: 130 });
  expect(onSeek).toHaveBeenLastCalledWith(4800);
});

test("a cancelled drag leaves alone a playhead it did not move", async () => {
  const { onSeek } = await showLayer([["a", 30]]);
  await updateSection("cues", { playheadFollowsDrag: false });
  fireEvent.pointerDown(marker("a"), { button: 0, clientX: 100 });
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
  fireEvent.doubleClick(marker("a"));
  expect(useCueSession.getState().editing).toBeNull();
  act(() => resetShowMode());
});
