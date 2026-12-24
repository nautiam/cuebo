import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { MemoryBackend } from "../backend/memory";
import type { MediaAnalysis, ProjectDocument } from "../backend/port";
import { useDocument } from "../document/store";
import { forgetMedia } from "../project/mediaCache";
import { boot } from "../services";
import { openApp, sampleProject, startApp } from "../test/app";
import { type CanvasCall, pinLines, recordCanvas } from "../test/canvas";
import { Timeline } from "./Timeline";

class FakeResizeObserver {
  constructor(private readonly report: (entries: unknown[]) => void) {}
  observe(target: Element) {
    this.report([{ target, contentRect: { width: 800, height: 240 } }]);
  }
  unobserve() {}
  disconnect() {}
}

let drawn: CanvasCall[] = [];
beforeEach(() => {
  vi.stubGlobal("ResizeObserver", FakeResizeObserver);
  drawn = recordCanvas(".cue-canvas");
});
afterEach(() => vi.restoreAllMocks());

// One 60 s track at 48 kHz and 30 fps in an 800 px window: 3600 samples per pixel.
async function showTimeline(doc: ProjectDocument = sampleProject(["/music/song.wav"])) {
  await boot(new MemoryBackend(), "en");
  const onSeek = vi.fn();
  act(() => {
    useDocument.getState().reset(doc, true);
    useDocument.getState().selectTrack(doc.tracks[0]?.id ?? null);
  });
  render(<Timeline positionSamples={0} onSeek={onSeek} />);
  const wave = await screen.findByTestId("timeline-wave");
  return { onSeek, wave };
}

test("a click seeks to the nearest frame boundary; dragging on the ruler scrubs", async () => {
  const { onSeek, wave } = await showTimeline();
  fireEvent.pointerDown(wave, { button: 0, clientX: 101 });
  fireEvent.pointerUp(window, { clientX: 101 });
  // 363600 samples is 227.25 frames in.
  expect(onSeek).toHaveBeenLastCalledWith(363200);
  fireEvent.pointerDown(screen.getByTestId("timeline-ruler"), { button: 0, clientX: 101 });
  fireEvent.pointerMove(window, { clientX: 400 });
  expect(onSeek).toHaveBeenLastCalledWith(1440000);
  fireEvent.pointerMove(window, { clientX: 5000 });
  expect(onSeek).toHaveBeenLastCalledWith(2880000);
  fireEvent.pointerUp(window, { clientX: 5000 });
  onSeek.mockClear();
  fireEvent.pointerMove(window, { clientX: 300 });
  expect(onSeek).not.toHaveBeenCalled();
  fireEvent.pointerDown(screen.getByTestId("timeline-ruler"), { button: 0, clientX: 400 });
  expect(onSeek).toHaveBeenLastCalledWith(1440000);
});

test("a click in the pre-roll seeks before the start of the audio", async () => {
  const doc = sampleProject(["/music/song.wav"]);
  const [track] = doc.tracks;
  if (track) track.preRollSeconds = 5;
  const { onSeek, wave } = await showTimeline(doc);
  fireEvent.pointerDown(wave, { button: 0, clientX: 0 });
  fireEvent.pointerUp(window, { clientX: 0 });
  expect(onSeek).toHaveBeenLastCalledWith(-240000);
});

test("the wheel scrolls, Alt + wheel zooms around the cursor, a double click on the ruler fits all", async () => {
  const { onSeek, wave } = await showTimeline();
  const sampleAt = (clientX: number) => {
    fireEvent.pointerDown(wave, { button: 0, clientX });
    fireEvent.pointerUp(window, { clientX });
    return onSeek.mock.lastCall?.[0] as number;
  };
  fireEvent.wheel(wave, { deltaY: -500, altKey: true, clientX: 400 });
  expect(sampleAt(400)).toBe(1440000);
  const left = sampleAt(0);
  expect(left).toBeGreaterThan(800000);
  fireEvent.wheel(wave, { deltaY: 100, clientX: 400 });
  expect(sampleAt(0)).toBeGreaterThan(left);
  fireEvent.wheel(wave, { deltaY: 200, ctrlKey: true, clientX: 400 });
  expect(sampleAt(0)).toBeLessThan(left);
  fireEvent.doubleClick(screen.getByTestId("timeline-ruler"));
  expect(sampleAt(0)).toBe(0);
  expect(sampleAt(800)).toBe(2880000);
});

test("dragging the overview box scrolls the view", async () => {
  const { onSeek, wave } = await showTimeline();
  fireEvent.wheel(wave, { deltaY: -500, altKey: true, clientX: 0 });
  const box = screen.getByTestId("overview-box");
  // The view starts at the left and is 1 / e of the track wide.
  expect(box.style.left).toBe("0px");
  expect(Number.parseFloat(box.style.width)).toBeCloseTo(800 / Math.E, 3);
  fireEvent.pointerDown(box, { button: 0, clientX: 100 });
  fireEvent.pointerMove(window, { clientX: 300 });
  fireEvent.pointerUp(window, { clientX: 300 });
  expect(box.style.left).toBe("200px");
  fireEvent.pointerDown(wave, { button: 0, clientX: 0 });
  fireEvent.pointerUp(window, { clientX: 0 });
  expect(onSeek).toHaveBeenLastCalledWith(720000);
});

test("loading, error and missing media each show their own state", async () => {
  class SlowBackend extends MemoryBackend {
    override analyzeMedia(path: string): Promise<MediaAnalysis> {
      return path === "/music/slow.wav" ? new Promise(() => {}) : super.analyzeMedia(path);
    }
  }
  const backend = new SlowBackend();
  backend.seedMedia("/music/bad.wav", { code: "decode", message: "x" });
  backend.markMediaMissing("/music/gone.wav");
  backend.seedProject(
    "/shows/a.cuebo",
    sampleProject(["/music/slow.wav", "/music/bad.wav", "/music/gone.wav", null]),
  );
  const app = await startApp(backend);
  await act(() => app.services.lifecycle.openProject("/shows/a.cuebo"));
  const timeline = within(screen.getByTestId("timeline"));
  const rows = screen.getAllByRole("option");

  expect(timeline.getByText("Reading audio…")).toBeTruthy();
  await app.user.click(rows[1] as HTMLElement);
  expect(await timeline.findByText("This audio file could not be read.")).toBeTruthy();
  await app.user.click(rows[2] as HTMLElement);
  expect(timeline.getByText("The audio file was not found.")).toBeTruthy();
  await app.user.click(timeline.getByRole("button", { name: "Locate File…" }));
  expect(screen.getByRole("dialog")).toBeTruthy();
  await app.user.keyboard("{Escape}");
  await app.user.click(rows[3] as HTMLElement);
  expect(timeline.getByText("No audio file")).toBeTruthy();
});

test("wheel events that arrive before the next paint add up", async () => {
  const { onSeek, wave } = await showTimeline();
  act(() => {
    for (let i = 0; i < 3; i++) fireEvent.wheel(wave, { deltaY: -500, altKey: true, clientX: 0 });
  });
  // Three steps of e: 3600 / e^3 samples per pixel, so 800 px in is 143389 samples.
  fireEvent.pointerDown(wave, { button: 0, clientX: 800 });
  fireEvent.pointerUp(window, { clientX: 800 });
  expect(onSeek).toHaveBeenLastCalledWith(144000);
});

test("while it plays the view turns the page with the playhead, unless scrolled away by hand", async () => {
  await boot(new MemoryBackend(), "en");
  const doc = sampleProject(["/music/song.wav"]);
  const onSeek = vi.fn();
  act(() => {
    useDocument.getState().reset(doc, true);
    useDocument.getState().selectTrack(doc.tracks[0]?.id ?? null);
  });
  const show = (positionSamples: number, playing: boolean) => (
    <Timeline positionSamples={positionSamples} onSeek={onSeek} playing={playing} />
  );
  const { rerender } = render(show(0, false));
  const wave = await screen.findByTestId("timeline-wave");
  const leftEdge = () => {
    fireEvent.pointerDown(wave, { button: 0, clientX: 0 });
    fireEvent.pointerUp(window, { clientX: 0 });
    return onSeek.mock.lastCall?.[0] as number;
  };
  // Zoomed in by e^2 at the left: the view shows the first 389769 samples.
  fireEvent.wheel(wave, { deltaY: -1000, altKey: true, clientX: 0 });
  rerender(show(0, true));
  rerender(show(300000, true));
  expect(leftEdge()).toBe(0);
  rerender(show(400000, true));
  expect(leftEdge()).toBe(400000);

  fireEvent.wheel(wave, { deltaY: 400 });
  const scrolled = leftEdge();
  expect(scrolled).toBe(595200);
  rerender(show(410000, true));
  expect(leftEdge()).toBe(scrolled);
  // Stopped, a move of the playhead brings it back into view.
  rerender(show(420000, false));
  expect(leftEdge()).toBe(420800);
});

function withCue(doc: ProjectDocument, frame: number): ProjectDocument {
  const cue = {
    id: "cue-1",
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
  return { ...doc, cues: [cue] };
}

const markerX = () => pinLines(drawn).at(-1)?.x;

test("clicking the empty waveform moves the playhead and clears the selection", async () => {
  const { onSeek, wave } = await showTimeline(withCue(sampleProject(["/music/song.wav"]), 900));
  act(() => useDocument.getState().selectCues(["cue-1"]));
  fireEvent.pointerDown(wave, { button: 0, clientX: 200 });
  fireEvent.pointerUp(window, { clientX: 200 });
  expect(onSeek).toHaveBeenLastCalledWith(720000);
  expect(useDocument.getState().selectedCueIds).toEqual([]);
});

test("markers follow zoom and scroll", async () => {
  // Frame 900 is 30 s in: the middle of an 800 px window showing all 60 s.
  const { wave } = await showTimeline(withCue(sampleProject(["/music/song.wav"]), 900));
  expect(markerX()).toBeCloseTo(400);
  fireEvent.wheel(wave, { deltaY: -500, altKey: true, clientX: 400 });
  expect(markerX()).toBeCloseTo(400);
  fireEvent.wheel(wave, { deltaY: 100, clientX: 400 });
  expect(markerX()).toBeCloseTo(300);
  fireEvent.wheel(wave, { deltaY: -500, altKey: true, clientX: 100 });
  expect(markerX()).toBeGreaterThan(300);
});

function manyCues(doc: ProjectDocument, count: number): ProjectDocument {
  const cues = Array.from({ length: count }, (_, i) => ({
    id: `c${i}`,
    trackId: doc.tracks[0]?.id ?? "",
    frame: i * 5,
    typeId: doc.cueTypes[i % 2]?.id ?? "",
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
  return { ...doc, cues };
}

async function showMany() {
  const doc = manyCues(sampleProject(["/music/song.wav"]), 300);
  await boot(new MemoryBackend(), "en");
  act(() => {
    useDocument.getState().reset(doc, true);
    useDocument.getState().selectTrack(doc.tracks[0]?.id ?? null);
  });
  const onSeek = vi.fn();
  const view = render(<Timeline positionSamples={0} onSeek={onSeek} onEditCue={() => {}} />);
  await screen.findByTestId("timeline-wave");
  expect(pinLines(drawn)).toHaveLength(300);
  return { ...view, onSeek };
}

test("a moving playhead draws no pin again while the view stands still", async () => {
  const { rerender, onSeek } = await showMany();
  const before = drawn.length;
  for (const position of [4800, 9600, 48000]) {
    rerender(<Timeline positionSamples={position} onSeek={onSeek} onEditCue={() => {}} />);
  }
  expect(document.querySelector(".timeline-playhead")).toBeTruthy();
  expect(drawn.length).toBe(before);
});

test("a chosen cue is drawn selected, over the pins around it", async () => {
  await showMany();
  act(() => useDocument.getState().selectCues(["c10"], "c10"));
  // Frame 50 is 22.2 px in.
  expect(pinLines(drawn).at(-1)).toMatchObject({ x: 22, width: 2 });
});

test("the loop is drawn over the ruler, and its edges move A and B", async () => {
  const { setLoopPoint, loopFor } = await import("../transport/loop");
  const { setShowMode } = await import("../show/showMode");
  await showTimeline();
  const id = useDocument.getState().selectedTrackId ?? "";
  expect(screen.queryByTestId("timeline-loop")).toBeNull();
  act(() => {
    setLoopPoint(id, "a", 10);
    setLoopPoint(id, "b", 20);
  });
  const band = screen.getByTestId("timeline-loop");
  // 3600 samples a pixel: 10 s is 133.3 px in, and the loop as wide.
  expect(Number.parseFloat(band.style.left)).toBeCloseTo(133.33, 1);
  expect(Number.parseFloat(band.style.width)).toBeCloseTo(133.33, 1);
  fireEvent.pointerDown(screen.getByTestId("loop-edge-b"), { button: 0, clientX: 400 });
  expect(loopFor(id)).toMatchObject({ a: 10, b: 30 });
  // Past A, the edge carries A along instead, on a frame boundary.
  fireEvent.pointerMove(window, { clientX: 50 });
  fireEvent.pointerUp(window, { clientX: 50 });
  expect(loopFor(id).a).toBeCloseTo(113 / 30, 6);
  expect(loopFor(id).b).toBe(30);
  await act(() => setShowMode(true));
  expect(screen.queryByTestId("loop-edge-a")).toBeNull();
  await act(() => setShowMode(false));
});

test("an engine's loop is drawn on only once it plays it, and the edge being dragged leads", async () => {
  const { setLoopPoint, setLoopOn, useLoops } = await import("../transport/loop");
  await showTimeline();
  const id = useDocument.getState().selectedTrackId ?? "";
  act(() => {
    useLoops.setState({ engine: true });
    setLoopPoint(id, "a", 10);
    setLoopPoint(id, "b", 20);
    setLoopOn(id, true);
  });
  const band = () => screen.getByTestId("timeline-loop");
  // Asked for, but the engine plays no loop: not drawn as playing.
  expect(band().dataset.on).toBeUndefined();
  act(() => useLoops.setState({ heard: { trackId: id, startSeconds: 10, endSeconds: 20.5 } }));
  expect(band().dataset.on).toBe("true");
  expect(Number.parseFloat(band().style.width)).toBeCloseTo(140, 1);
  // While B is dragged the band follows the pointer, not the engine's last word.
  fireEvent.pointerDown(screen.getByTestId("loop-edge-b"), { button: 0, clientX: 400 });
  expect(Number.parseFloat(band().style.width)).toBeCloseTo(266.67, 1);
  fireEvent.pointerUp(window, { clientX: 400 });
  expect(Number.parseFloat(band().style.width)).toBeCloseTo(140, 1);
  act(() => useLoops.setState({ engine: false, heard: null }));
});

test("a loop on over the whole track, with no A or B, is drawn and has its edges", async () => {
  const { setLoopOn } = await import("../transport/loop");
  await showTimeline();
  const id = useDocument.getState().selectedTrackId ?? "";
  act(() => setLoopOn(id, true));
  expect(Number.parseFloat(screen.getByTestId("timeline-loop").style.left)).toBeCloseTo(0, 1);
  expect(screen.getByTestId("loop-edge-b")).not.toBeNull();
});

test("a deep view reads the samples under it, without the track's LTC channels", async () => {
  const backend = new MemoryBackend();
  const samples = Float32Array.from(
    { length: 96_000 },
    (_, i) => (Math.sin(i * 0.37) * (i % 977)) / 977,
  );
  const buckets = Array.from({ length: 375 }, (_, i) => samples.subarray(i * 256, (i + 1) * 256));
  backend.seedMedia("/music/song.wav", {
    sampleRate: 48000,
    channels: 4,
    frames: samples.length,
    framesPerBucket: 256,
    min: Float32Array.from(buckets, (bucket) => Math.min(...bucket)),
    max: Float32Array.from(buckets, (bucket) => Math.max(...bucket)),
    ltcHint: null,
  });
  backend.seedSamples("/music/song.wav", samples);
  await boot(backend, "en");
  const doc = sampleProject(["/music/song.wav"]);
  const [track] = doc.tracks;
  if (track) track.ltcChannels = [3, 1];
  act(() => {
    useDocument.getState().reset(doc, true);
    useDocument.getState().selectTrack(track?.id ?? null);
  });
  // Two seconds in 800 px is 120 samples a pixel: finer than a bucket of the peaks.
  render(<Timeline positionSamples={0} onSeek={vi.fn()} />);
  await screen.findByTestId("timeline-wave");
  await waitFor(() => expect(backend.windows()).toEqual([["/music/song.wav", [1, 3], 0, 96_000]]));
});

test("a waveform that fails to draw takes nothing else away, is logged, and is tried again on the next track", async () => {
  vi.spyOn(console, "error").mockImplementation(() => {});
  const logged = vi.fn();
  vi.stubGlobal("reportError", logged);
  vi.stubGlobal("devicePixelRatio", -1);
  const { user, services } = await openApp(sampleProject(["/music/a.wav", "/music/b.wav"]));
  await screen.findByText("Could not draw the waveform");
  expect(logged).toHaveBeenCalledWith(expect.objectContaining({ name: "RangeError" }));
  screen.getByRole("grid");
  await user.click(screen.getByRole("button", { name: /^Play/ }));
  expect(services.transport.getState().status).toBe("playing");
  await user.click(screen.getByRole("button", { name: /^Pause/ }));
  expect(services.transport.getState().status).toBe("paused");
  vi.stubGlobal("devicePixelRatio", 1);
  await user.click(within(screen.getByTestId("track-panel")).getByText("b"));
  await screen.findByTestId("timeline-wave");
});

test("a waveform that failed to draw is tried again once its file is read again", async () => {
  vi.spyOn(console, "error").mockImplementation(() => {});
  const logged = vi.fn();
  vi.stubGlobal("reportError", logged);
  vi.stubGlobal("devicePixelRatio", -1);
  await openApp(sampleProject(["/music/a.wav"]));
  await screen.findByText("Could not draw the waveform");
  logged.mockClear();
  act(() => forgetMedia("/music/a.wav"));
  await waitFor(() => expect(logged).toHaveBeenCalled());
  screen.getByText("Could not draw the waveform");
  vi.stubGlobal("devicePixelRatio", 1);
  act(() => forgetMedia("/music/a.wav"));
  await screen.findByTestId("timeline-wave");
  expect(screen.queryByText("Could not draw the waveform")).toBeNull();
});
