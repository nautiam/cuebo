import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { MemoryBackend } from "../backend/memory";
import type { MediaRef, ProjectDocument, VideoSlot } from "../backend/port";
import { useDocument } from "../document/store";
import { boot, ServicesProvider } from "../services";
import { useShowMode } from "../show/showMode";
import { sampleProject } from "../test/app";
import { useMixPreview } from "../transport/engineTracks";
import { useLineUp } from "./lineUp";
import { Timeline } from "./Timeline";

const durations = vi.hoisted(() => new Map<string, number>());
vi.mock("./videoDuration", () => ({
  useVideoDuration: (path: string | null) => (path ? (durations.get(path) ?? null) : null),
}));

class FakeResizeObserver {
  constructor(private readonly report: (entries: unknown[]) => void) {}
  observe(target: Element) {
    this.report([{ target, contentRect: { width: 800, height: 240 } }]);
  }
  unobserve() {}
  disconnect() {}
}

beforeEach(() => {
  vi.stubGlobal("ResizeObserver", FakeResizeObserver);
  durations.clear();
  useLineUp.setState({ on: true });
});

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  useShowMode.setState({ on: false });
});

function video(path: string, offsetSeconds: number, hidden = false): MediaRef {
  return { relativePath: null, absolutePath: path, offsetSeconds, hidden, gainDb: 0, muted: false };
}

// One 60 s track at 48 kHz and 30 fps in an 800 px window: 3600 samples a pixel, 40 px for 3 s.
async function showLanes(
  media: Partial<Record<VideoSlot, MediaRef>> = {},
  backend = new MemoryBackend(),
) {
  const doc: ProjectDocument = sampleProject(["/music/song.wav"]);
  const [track] = doc.tracks;
  if (track) track.media = { ...track.media, ...media };
  const services = await boot(backend, "en");
  const onSeek = vi.fn();
  act(() => {
    useDocument.getState().reset(doc, true);
    useDocument.getState().selectTrack(doc.tracks[0]?.id ?? null);
  });
  render(
    <ServicesProvider value={services}>
      <Timeline positionSamples={0} onSeek={onSeek} />
    </ServicesProvider>,
  );
  await screen.findByTestId("timeline-wave");
  return { onSeek, trackId: track?.id ?? "" };
}

const offset = (slot: VideoSlot) =>
  useDocument.getState().document.tracks[0]?.media[slot]?.offsetSeconds;
const bar = (slot: VideoSlot) => screen.getByTestId(`lineup-bar-${slot}`);
const px = (element: HTMLElement, side: "left" | "width") => Number.parseFloat(element.style[side]);

function drag(element: HTMLElement, from: number, to: number, shiftKey = false) {
  fireEvent.pointerDown(element, { button: 0, clientX: from });
  fireEvent.pointerMove(window, { clientX: to, shiftKey });
  fireEvent.pointerUp(window, { clientX: to, shiftKey });
}

test("off, the ruler has no lanes; on, one lane for each video slot with a file", async () => {
  useLineUp.setState({ on: false });
  durations.set("/video/a.mp4", 12);
  await showLanes({ aux2: video("/video/a.mp4", 3) });
  expect(screen.queryByTestId("lineup-lanes")).toBeNull();
  act(() => useLineUp.setState({ on: true }));
  expect(screen.queryByTestId("lineup-bar-aux1")).toBeNull();
  expect(bar("aux2").textContent).toContain("a.mp4");
  expect(px(bar("aux2"), "left")).toBeCloseTo(40, 3);
  expect(px(bar("aux2"), "width")).toBeCloseTo(160, 3);
});

test("a video with no length known runs to the end of the track, faint, and still drags", async () => {
  await showLanes({ aux1: video("/video/gone.mp4", 3) });
  expect(bar("aux1").dataset.unknown).toBe("true");
  expect(px(bar("aux1"), "width")).toBeCloseTo(760, 3);
  drag(bar("aux1"), 100, 140);
  expect(offset("aux1")).toBeCloseTo(6, 9);
});

test("a hidden slot keeps its lane, drawn faint", async () => {
  await showLanes({ aux1: video("/video/a.mp4", 0, true) });
  expect(screen.getByTestId("lineup-lane-aux1").dataset.hidden).toBe("true");
});

test("a drag snaps the offset to a frame, Shift to the millisecond, as one undo step", async () => {
  await showLanes({ aux1: video("/video/a.mp4", 1) });
  // 41 px is 3.075 s: frame 92 at 30 fps.
  drag(bar("aux1"), 100, 141);
  expect(offset("aux1")).toBeCloseTo(1 + 92 / 30, 9);
  act(() => useDocument.getState().undo());
  expect(offset("aux1")).toBe(1);
  expect(useDocument.getState().canUndo).toBe(false);
  drag(bar("aux1"), 100, 141, true);
  expect(offset("aux1")).toBeCloseTo(4.075, 9);
});

test("the document changes only on release; the bar follows the pointer meanwhile", async () => {
  await showLanes({ aux1: video("/video/a.mp4", 1) });
  const before = px(bar("aux1"), "left");
  fireEvent.pointerDown(bar("aux1"), { button: 0, clientX: 100 });
  fireEvent.pointerMove(window, { clientX: 140 });
  expect(offset("aux1")).toBe(1);
  expect(px(bar("aux1"), "left")).toBeCloseTo(before + 40, 3);
  fireEvent.pointerUp(window, { clientX: 140 });
  expect(offset("aux1")).toBeCloseTo(4, 9);
});

test("the offset stays within an hour either way, negative included", async () => {
  await showLanes({ aux1: video("/video/a.mp4", -2.5) });
  drag(bar("aux1"), 100, 1_000_000);
  expect(offset("aux1")).toBe(3600);
  drag(bar("aux1"), 100, -1_000_000);
  expect(offset("aux1")).toBe(-3600);
});

test("a click with no move keeps a negative offset and makes no undo step", async () => {
  await showLanes({ aux1: video("/video/a.mp4", -2.5) });
  drag(bar("aux1"), 100, 100);
  expect(offset("aux1")).toBe(-2.5);
  expect(useDocument.getState().canUndo).toBe(false);
});

test("Escape gives up the drag, and goes no further", async () => {
  await showLanes({ aux1: video("/video/a.mp4", 1) });
  const later = vi.fn();
  window.addEventListener("keydown", later);
  const left = px(bar("aux1"), "left");
  fireEvent.pointerDown(bar("aux1"), { button: 0, clientX: 100 });
  fireEvent.pointerMove(window, { clientX: 160 });
  fireEvent.keyDown(window, { key: "Escape" });
  expect(px(bar("aux1"), "left")).toBeCloseTo(left, 3);
  fireEvent.pointerMove(window, { clientX: 200 });
  fireEvent.pointerUp(window, { clientX: 200 });
  window.removeEventListener("keydown", later);
  expect(offset("aux1")).toBe(1);
  expect(useDocument.getState().canUndo).toBe(false);
  expect(later).not.toHaveBeenCalled();
  // Outside a drag Escape goes on as before.
  fireEvent.keyDown(window, { key: "Escape" });
});

test("Show Mode locks the drag", async () => {
  await showLanes({ aux1: video("/video/a.mp4", 1) });
  act(() => useShowMode.setState({ on: true }));
  drag(bar("aux1"), 100, 140);
  expect(offset("aux1")).toBe(1);
  expect(bar("aux1").dataset.locked).toBe("true");
});

test("a drag on a bar neither seeks nor clears the cues chosen; the waveform still seeks", async () => {
  const { onSeek } = await showLanes({ aux1: video("/video/a.mp4", 1) });
  const select = vi.spyOn(useDocument.getState(), "selectCues");
  drag(bar("aux1"), 100, 140);
  expect(onSeek).not.toHaveBeenCalled();
  expect(select).not.toHaveBeenCalled();
  fireEvent.pointerDown(screen.getByTestId("timeline-wave"), { button: 0, clientX: 400 });
  fireEvent.pointerUp(window, { clientX: 400 });
  expect(onSeek).toHaveBeenLastCalledWith(1440000);
  expect(offset("aux1")).toBeCloseTo(4, 9);
});

test("a track with no Media 2 or 3 says so", async () => {
  await showLanes();
  expect(screen.getByTestId("lineup-lanes").textContent).toBe("No Media 2 or 3 on this track");
});

// Two tracks, each with a video on slot 1; the first is selected.
async function showTwo() {
  const doc: ProjectDocument = sampleProject(["/music/one.wav", "/music/two.wav"]);
  doc.tracks.forEach((track, index) => {
    track.media = { ...track.media, aux1: video(`/video/${index}.mp4`, 1) };
  });
  const services = await boot(new MemoryBackend(), "en");
  act(() => {
    useDocument.getState().reset(doc, true);
    useDocument.getState().selectTrack(doc.tracks[0]?.id ?? null);
  });
  const view = render(
    <ServicesProvider value={services}>
      <Timeline positionSamples={0} onSeek={vi.fn()} />
    </ServicesProvider>,
  );
  await screen.findByTestId("timeline-wave");
  const offsets = () =>
    useDocument.getState().document.tracks.map((t) => t.media.aux1?.offsetSeconds);
  return { doc, view, offsets };
}

test("a track chosen during a drag ends it: nothing is written to either track", async () => {
  const { doc, offsets } = await showTwo();
  fireEvent.pointerDown(bar("aux1"), { button: 0, clientX: 100 });
  fireEvent.pointerMove(window, { clientX: 140 });
  act(() => useDocument.getState().selectTrack(doc.tracks[1]?.id ?? null));
  // The second track's bar shows its own offset, not the dragged one.
  const second = await screen.findByTestId("lineup-bar-aux1");
  expect(px(second, "left")).toBeCloseTo(1 * (48000 / 3600), 3);
  fireEvent.pointerMove(window, { clientX: 180 });
  fireEvent.pointerUp(window, { clientX: 180 });
  expect(offsets()).toEqual([1, 1]);
  expect(useDocument.getState().canUndo).toBe(false);
});

test("Show Mode turned on during a drag ends it, and nothing is written", async () => {
  await showLanes({ aux1: video("/video/a.mp4", 1) });
  fireEvent.pointerDown(bar("aux1"), { button: 0, clientX: 100 });
  fireEvent.pointerMove(window, { clientX: 140 });
  const dragged = px(bar("aux1"), "left");
  act(() => useShowMode.setState({ on: true }));
  // The bar is back where the offset is at once, not where the pointer took it.
  expect(px(bar("aux1"), "left")).toBeCloseTo(dragged - 40, 3);
  fireEvent.pointerMove(window, { clientX: 180 });
  expect(px(bar("aux1"), "left")).toBeCloseTo(dragged - 40, 3);
  fireEvent.pointerUp(window, { clientX: 180 });
  expect(offset("aux1")).toBe(1);
  expect(useDocument.getState().canUndo).toBe(false);
});

test("Line-Up turned off during a drag ends it, and nothing is written", async () => {
  await showLanes({ aux1: video("/video/a.mp4", 1) });
  fireEvent.pointerDown(bar("aux1"), { button: 0, clientX: 100 });
  fireEvent.pointerMove(window, { clientX: 140 });
  act(() => useLineUp.setState({ on: false }));
  fireEvent.pointerUp(window, { clientX: 140 });
  expect(offset("aux1")).toBe(1);
});

test("a timeline taken away during a drag lets go of the pointer and of Escape", async () => {
  const { view } = await showTwo();
  const later = vi.fn();
  fireEvent.pointerDown(bar("aux1"), { button: 0, clientX: 100 });
  fireEvent.pointerMove(window, { clientX: 140 });
  view.unmount();
  window.addEventListener("keydown", later);
  fireEvent.keyDown(window, { key: "Escape" });
  window.removeEventListener("keydown", later);
  // Escape is no longer taken by a drag that is gone.
  expect(later).toHaveBeenCalled();
  fireEvent.pointerUp(window, { clientX: 140 });
  expect(useDocument.getState().document.tracks[0]?.media.aux1?.offsetSeconds).toBe(1);
  expect(useDocument.getState().canUndo).toBe(false);
});

test("an offset off the frame grid stays put until the pointer really moves", async () => {
  // 1.0105 s is on no frame at 30 fps.
  await showLanes({ aux1: video("/video/a.mp4", 1.0105) });
  fireEvent.pointerDown(bar("aux1"), { button: 0, clientX: 100 });
  fireEvent.pointerMove(window, { clientX: 100 });
  fireEvent.pointerMove(window, { clientX: 102 });
  fireEvent.pointerUp(window, { clientX: 102 });
  expect(offset("aux1")).toBe(1.0105);
  expect(useDocument.getState().canUndo).toBe(false);
});

test("a zoom during a drag keeps the scale the drag started with", async () => {
  await showLanes({ aux1: video("/video/a.mp4", 1) });
  fireEvent.pointerDown(bar("aux1"), { button: 0, clientX: 100 });
  fireEvent.pointerMove(window, { clientX: 120 });
  fireEvent.wheel(screen.getByTestId("timeline-wave"), { deltaY: -500, altKey: true, clientX: 0 });
  fireEvent.pointerMove(window, { clientX: 140 });
  fireEvent.pointerUp(window, { clientX: 140 });
  // 40 px at 3600 samples a pixel, as when the drag began: 3 s.
  expect(offset("aux1")).toBeCloseTo(4, 9);
});

const gain = (slot: VideoSlot) => useDocument.getState().document.tracks[0]?.media[slot]?.gainDb;
const muted = (slot: VideoSlot) => useDocument.getState().document.tracks[0]?.media[slot]?.muted;

test("dragging a slot's volume is heard as it goes and is one undo step on release", async () => {
  await showLanes({ aux1: video("/media/click.wav", 0) });
  const slider = screen.getByRole("slider", { name: "Volume of Media 2" });
  fireEvent.pointerDown(slider);
  fireEvent.change(slider, { target: { value: "-6" } });
  fireEvent.change(slider, { target: { value: "-12" } });
  expect(gain("aux1")).toBe(0);
  expect(useMixPreview.getState().preview).toMatchObject({ slot: "aux1", gainDb: -12 });
  expect(screen.getByText("−12 dB")).toBeTruthy();
  fireEvent.pointerUp(slider);
  expect(gain("aux1")).toBe(-12);
  expect(useMixPreview.getState().preview).toBeNull();
  act(() => useDocument.getState().undo());
  expect(gain("aux1")).toBe(0);
  expect(useDocument.getState().canUndo).toBe(false);
});

test("mute flips the slot's muted flag as one undo step", async () => {
  await showLanes({ aux2: video("/media/click.wav", 0) });
  const mute = screen.getByRole("button", { name: "Mute Media 3" });
  expect(mute.getAttribute("aria-pressed")).toBe("false");
  fireEvent.click(mute);
  expect(muted("aux2")).toBe(true);
  expect(mute.getAttribute("aria-pressed")).toBe("true");
  act(() => useDocument.getState().undo());
  expect(muted("aux2")).toBe(false);
  expect(useDocument.getState().canUndo).toBe(false);
});

test("a slot with sound gets a waveform as long as its file; a video without sound keeps its bar", async () => {
  await showLanes({ aux1: video("/media/click.wav", 3), aux2: video("/video/a.mp4", 0) });
  expect(await screen.findByTestId("lineup-wave-aux1")).toBeTruthy();
  expect(bar("aux1").dataset.audio).toBe("true");
  // The memory backend makes a 60 s file of what it has not been told about.
  expect(bar("aux1").dataset.unknown).toBeUndefined();
  expect(px(bar("aux1"), "left")).toBeCloseTo(40, 3);
  expect(screen.queryByTestId("lineup-wave-aux2")).toBeNull();
  expect(bar("aux2").dataset.audio).toBeUndefined();
});

test("Show Mode locks the volume and mute, as it locks the offset", async () => {
  await showLanes({ aux1: video("/media/click.wav", 0) });
  act(() => useShowMode.setState({ on: true }));
  const slider = screen.getByRole("slider", { name: "Volume of Media 2" }) as HTMLInputElement;
  const mute = screen.getByRole("button", { name: "Mute Media 2" }) as HTMLButtonElement;
  expect(slider.disabled).toBe(true);
  expect(mute.disabled).toBe(true);
});

test("Show Mode turned on during a volume drag writes nothing", async () => {
  await showLanes({ aux1: video("/media/click.wav", 0) });
  const slider = screen.getByRole("slider", { name: "Volume of Media 2" });
  fireEvent.change(slider, { target: { value: "-20" } });
  act(() => useShowMode.setState({ on: true }));
  expect(useMixPreview.getState().preview).toBeNull();
  fireEvent.pointerUp(slider);
  expect(gain("aux1")).toBe(0);
  expect(useDocument.getState().canUndo).toBe(false);
});
