import { act, createEvent, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { Profiler } from "react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { MemoryBackend } from "../backend/memory";
import type { Cue, ProjectDocument } from "../backend/port";
import { useDocument } from "../document/store";
import { boot } from "../services";
import { updateSection } from "../settings/store";
import { resetShowMode, setShowMode } from "../show/showMode";
import { openApp, sampleProject } from "../test/app";
import { cueOf, songProject } from "../test/cues";
import { createMockTransport } from "../transport/mock";
import type { View } from "./geometry";
import { Timeline } from "./Timeline";
import { useTimelineView } from "./viewStore";

class FakeResizeObserver {
  constructor(private readonly report: (entries: unknown[]) => void) {}
  observe(target: Element) {
    this.report([{ target, contentRect: { width: 800, height: 240 } }]);
  }
  unobserve() {}
  disconnect() {}
}

// jsdom lays nothing out, so each area this test draws in gets its place by hand.
function placeAreas(rects: Record<string, { top: number; height: number }>) {
  const original = Element.prototype.getBoundingClientRect;
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
    for (const [selector, { top, height }] of Object.entries(rects)) {
      if (this.matches(selector)) {
        return {
          left: 0,
          top,
          width: 800,
          height,
          right: 800,
          bottom: top + height,
          x: 0,
          y: top,
          toJSON() {},
        };
      }
    }
    return original.call(this);
  });
}

beforeEach(() => {
  vi.stubGlobal("ResizeObserver", FakeResizeObserver);
  Element.prototype.scrollIntoView = () => {};
  placeAreas({ ".timeline-wave": { top: 24, height: 216 } });
});

afterEach(() => {
  vi.restoreAllMocks();
  resetShowMode();
});

function cue(doc: ProjectDocument, id: string, frame: number): Cue {
  return {
    id,
    trackId: doc.tracks[0]?.id ?? "",
    frame,
    typeId: doc.cueTypes[0]?.id ?? "",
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

// 60 s at 30 fps in 800 px: frames 300, 900 and 1500 sit at x 133, 400 and 667.
async function showThree() {
  await boot(new MemoryBackend(), "en");
  const base = sampleProject(["/music/song.wav", "/music/other.wav"]);
  const other = { ...cue(base, "x", 300), trackId: base.tracks[1]?.id ?? "" };
  const doc = {
    ...base,
    cues: [cue(base, "a", 300), cue(base, "b", 900), cue(base, "c", 1500), other],
  };
  const onSeek = vi.fn();
  act(() => {
    useDocument.getState().reset(doc, true);
    useDocument.getState().selectTrack(doc.tracks[0]?.id ?? null);
  });
  // Each commit of the tree below counts; a drawn box should not make one.
  const commits = vi.fn();
  const view = render(
    <Profiler id="timeline" onRender={commits}>
      <Timeline positionSamples={0} onSeek={onSeek} />
    </Profiler>,
  );
  const wave = await screen.findByTestId("timeline-wave");
  return { onSeek, wave, commits, doc, unmount: view.unmount };
}

const selected = () => useDocument.getState().selectedCueIds;
// The box element stays in place while hidden, so that drawing it renders nothing.
const box = () => document.querySelector<HTMLElement>(".marquee:not([hidden])");

function sweep(
  from: HTMLElement,
  fromX: number,
  toX: number,
  init: { shiftKey?: boolean; fromY?: number; toY?: number } = {},
) {
  const { shiftKey = false, fromY = 100, toY = 150 } = init;
  fireEvent.pointerDown(from, { button: 0, clientX: fromX, clientY: fromY, shiftKey });
  fireEvent.pointerMove(window, { clientX: toX, clientY: toY, shiftKey });
  fireEvent.pointerUp(window, { clientX: toX, clientY: toY, shiftKey });
}

test("a box over two of three pins selects those two", async () => {
  const { wave, onSeek } = await showThree();
  fireEvent.pointerDown(wave, { button: 0, clientX: 100, clientY: 100 });
  fireEvent.pointerMove(window, { clientX: 450, clientY: 150 });
  expect(box()).toBeTruthy();
  fireEvent.pointerUp(window, { clientX: 450, clientY: 150 });
  expect(box()).toBeNull();
  expect(selected()).toEqual(["a", "b"]);
  expect(onSeek).not.toHaveBeenCalled();
});

test("Shift adds the box to the selection", async () => {
  const { wave } = await showThree();
  act(() => useDocument.getState().selectCues(["c"], "c"));
  sweep(wave, 450, 300, { shiftKey: true });
  expect([...selected()].sort()).toEqual(["b", "c"]);
});

test("a box without Shift replaces the selection", async () => {
  const { wave } = await showThree();
  act(() => useDocument.getState().selectCues(["c"], "c"));
  sweep(wave, 100, 200);
  expect(selected()).toEqual(["a"]);
});

test("a box dragged past the edge stops at it", async () => {
  const { wave } = await showThree();
  fireEvent.pointerDown(wave, { button: 0, clientX: 500, clientY: 100 });
  fireEvent.pointerMove(window, { clientX: 5000, clientY: 900 });
  const drawn = box() as HTMLElement;
  expect(drawn.style.left).toBe("500px");
  expect(drawn.style.width).toBe("300px");
  expect(drawn.style.height).toBe(`${216 - 76}px`);
  fireEvent.pointerUp(window, { clientX: 5000, clientY: 900 });
  expect(selected()).toEqual(["c"]);
});

test("a drag shorter than the threshold is a click: it seeks and draws no box", async () => {
  const { wave, onSeek } = await showThree();
  fireEvent.pointerDown(wave, { button: 0, clientX: 200, clientY: 100 });
  fireEvent.pointerMove(window, { clientX: 203, clientY: 102 });
  expect(box()).toBeNull();
  fireEvent.pointerUp(window, { clientX: 203, clientY: 102 });
  expect(onSeek).toHaveBeenLastCalledWith(720000);
  expect(box()).toBeNull();
  expect(selected()).toEqual([]);
});

test("a drag that starts on a pin moves the cue and draws no box", async () => {
  await showThree();
  const pin = document.querySelector<HTMLElement>('[data-cue-id="b"]') as HTMLElement;
  fireEvent.pointerDown(pin, { button: 0, clientX: 400, clientY: 100 });
  fireEvent.pointerMove(window, { clientX: 490, clientY: 150 });
  expect(box()).toBeNull();
  fireEvent.pointerUp(window, { clientX: 490, clientY: 150 });
  const moved = useDocument.getState().document.cues.find((candidate) => candidate.id === "b");
  expect(moved?.frame).toBeGreaterThan(1000);
  expect(selected()).toEqual(["b"]);
});

test("Escape during the drag drops the box and leaves the selection alone", async () => {
  const { wave, onSeek } = await showThree();
  act(() => useDocument.getState().selectCues(["c"], "c"));
  fireEvent.pointerDown(wave, { button: 0, clientX: 100, clientY: 100 });
  fireEvent.pointerMove(window, { clientX: 450, clientY: 150 });
  fireEvent.keyDown(window, { key: "Escape" });
  expect(box()).toBeNull();
  fireEvent.pointerUp(window, { clientX: 450, clientY: 150 });
  expect(selected()).toEqual(["c"]);
  expect(onSeek).not.toHaveBeenCalled();
});

test("in Show Mode the box still selects and the document stays as it was", async () => {
  const { wave } = await showThree();
  await act(() => setShowMode(true));
  const before = useDocument.getState().document;
  sweep(wave, 300, 700);
  expect(selected()).toEqual(["b", "c"]);
  expect(useDocument.getState().document).toBe(before);
});

test("the box keeps the time it was pressed at when the view moves during the drag", async () => {
  const { wave } = await showThree();
  // Zoomed in by e at the left: 3600 / e samples per pixel, so x 10 is 0.28 s.
  fireEvent.wheel(wave, { deltaY: -500, altKey: true, clientX: 0 });
  fireEvent.pointerDown(wave, { button: 0, clientX: 10, clientY: 100 });
  fireEvent.pointerMove(window, { clientX: 1, clientY: 150 });
  // 400 px to the right is about 11 s: the press is now left of the view, so the box starts at 0.
  fireEvent.wheel(wave, { deltaY: 400, clientX: 400 });
  expect(box()?.style.left).toBe("0px");
  expect(box()?.style.width).toBe("1px");
  fireEvent.pointerUp(window, { clientX: 1, clientY: 150 });
  // From 0.28 s to 11 s: a (10 s) only.
  expect(selected()).toEqual(["a"]);
});

test("a track chosen during the drag ends the box and selects nothing", async () => {
  const { wave, doc } = await showThree();
  fireEvent.pointerDown(wave, { button: 0, clientX: 100, clientY: 100 });
  fireEvent.pointerMove(window, { clientX: 450, clientY: 150 });
  act(() => useDocument.getState().selectTrack(doc.tracks[1]?.id ?? null));
  act(() => useDocument.getState().selectCues(["x"], "x"));
  fireEvent.pointerUp(window, { clientX: 450, clientY: 150 });
  expect(selected()).toEqual(["x"]);
});

test("a timeline taken away during the drag ends the box quietly", async () => {
  const { wave, unmount } = await showThree();
  const errors = vi.spyOn(console, "error");
  act(() => useDocument.getState().selectCues(["c"], "c"));
  fireEvent.pointerDown(wave, { button: 0, clientX: 100, clientY: 100 });
  fireEvent.pointerMove(window, { clientX: 450, clientY: 150 });
  unmount();
  fireEvent.pointerUp(window, { clientX: 450, clientY: 150 });
  expect(selected()).toEqual(["c"]);
  expect(errors).not.toHaveBeenCalled();
});

test("leaving the window ends the box and changes nothing", async () => {
  const { wave } = await showThree();
  act(() => useDocument.getState().selectCues(["c"], "c"));
  fireEvent.pointerDown(wave, { button: 0, clientX: 100, clientY: 100 });
  fireEvent.pointerMove(window, { clientX: 450, clientY: 150 });
  fireEvent.blur(window);
  expect(box()).toBeNull();
  fireEvent.pointerUp(window, { clientX: 450, clientY: 150 });
  expect(selected()).toEqual(["c"]);
});

test("only the pointer that pressed moves and ends the box", async () => {
  const { wave } = await showThree();
  fireEvent.pointerDown(wave, { button: 0, clientX: 100, clientY: 100, pointerId: 1 });
  fireEvent.pointerMove(window, { clientX: 450, clientY: 150, pointerId: 2 });
  expect(box()).toBeNull();
  fireEvent.pointerMove(window, { clientX: 450, clientY: 150, pointerId: 1 });
  fireEvent.pointerUp(window, { clientX: 700, clientY: 150, pointerId: 2 });
  expect(box()).toBeTruthy();
  expect(selected()).toEqual([]);
  fireEvent.pointerUp(window, { clientX: 450, clientY: 150, pointerId: 1 });
  expect(selected()).toEqual(["a", "b"]);
});

test("Escape before the box is drawn is left to the rest of the app", async () => {
  const { wave } = await showThree();
  fireEvent.pointerDown(wave, { button: 0, clientX: 100, clientY: 100 });
  const key = createEvent.keyDown(window, { key: "Escape" });
  fireEvent(window, key);
  expect(key.defaultPrevented).toBe(false);
  fireEvent.pointerMove(window, { clientX: 450, clientY: 150 });
  fireEvent.pointerUp(window, { clientX: 450, clientY: 150 });
  expect(selected()).toEqual(["a", "b"]);
});

test("a Shift-click on the empty waveform moves the playhead and keeps the selection", async () => {
  const { wave, onSeek } = await showThree();
  act(() => useDocument.getState().selectCues(["c"], "c"));
  fireEvent.pointerDown(wave, { button: 0, clientX: 200, clientY: 100, shiftKey: true });
  fireEvent.pointerUp(window, { clientX: 200, clientY: 100, shiftKey: true });
  expect(onSeek).toHaveBeenLastCalledWith(720000);
  expect(selected()).toEqual(["c"]);
});

test("drawing the box commits nothing; only the selection does", async () => {
  const { wave, commits } = await showThree();
  commits.mockClear();
  fireEvent.pointerDown(wave, { button: 0, clientX: 100, clientY: 100 });
  for (const x of [150, 200, 300, 450]) fireEvent.pointerMove(window, { clientX: x, clientY: 150 });
  expect(box()).toBeTruthy();
  expect(commits).not.toHaveBeenCalled();
  fireEvent.pointerUp(window, { clientX: 450, clientY: 150 });
  expect(selected()).toEqual(["a", "b"]);
});

// 480 samples per pixel at 48 kHz and 30 fps: frames 30, 60 and 90 sit at x 100, 200 and 300.
const view: View = { startSample: 0, samplesPerPixel: 480, widthPx: 800 };

test("in the Timeline Breakdown a box touching one row selects only that row's cues", async () => {
  const base = songProject();
  const doc: ProjectDocument = {
    ...base,
    cues: [cueOf(base, "a", 30, 0), cueOf(base, "b", 60, 1), cueOf(base, "c", 90, 0)],
  };
  const transport = createMockTransport(() => 0);
  await openApp(doc, new MemoryBackend(), transport);
  await waitFor(() => expect(transport.getState().sampleRate).toBe(48000));
  await act(() => updateSection("layout", { breakdown: true }));
  act(() => useTimelineView.setState({ view, sampleRate: 48000 }));
  // Rows 30 px high from y 500: the first row is the first type's, the second the second's.
  const lanes = [...document.querySelectorAll(".breakdown-lane")];
  vi.restoreAllMocks();
  const original = Element.prototype.getBoundingClientRect;
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
    const row = lanes.indexOf(this);
    const top = row >= 0 ? 500 + row * 30 : this.matches(".breakdown-body") ? 500 : -1;
    if (top < 0) return original.call(this);
    const height = row >= 0 ? 30 : 30 * lanes.length;
    return {
      left: 0,
      top,
      width: 800,
      height,
      right: 800,
      bottom: top + height,
      x: 0,
      y: top,
      toJSON() {},
    };
  });
  const body = document.querySelector<HTMLElement>(".breakdown-lanes") as HTMLElement;
  sweep(body, 50, 350, { fromY: 505, toY: 520 });
  expect(selected()).toEqual(["a", "c"]);
  sweep(body, 50, 350, { fromY: 505, toY: 545 });
  expect([...selected()].sort()).toEqual(["a", "b", "c"]);
});
