import { act, renderHook } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { MemoryBackend } from "../backend/memory";
import type { MediaAnalysis } from "../backend/port";
import { initMediaCache } from "../project/mediaCache";
import { createMockTransport } from "../transport/mock";
import type { View } from "./geometry";
import { paintWaveform } from "./paint";
import { buildLevels, peakColumns } from "./peaks";
import {
  checkWindow,
  sampleLine,
  useSampleWindow,
  wantsSamples,
  windowColumns,
  windowToRead,
} from "./sampleWindows";

afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

function noise(length: number, seed = 7): Float32Array {
  let state = seed;
  return Float32Array.from({ length }, () => {
    state = (state * 1103515245 + 12345) % 2147483648;
    return state / 1073741824 - 1;
  });
}

function analysisOf(samples: Float32Array): MediaAnalysis {
  const buckets = Math.ceil(samples.length / 256);
  const min = new Float32Array(buckets);
  const max = new Float32Array(buckets);
  for (let bucket = 0; bucket < buckets; bucket++) {
    const part = samples.subarray(bucket * 256, (bucket + 1) * 256);
    min[bucket] = Math.min(...part);
    max[bucket] = Math.max(...part);
  }
  return {
    sampleRate: 48000,
    channels: 1,
    frames: samples.length,
    framesPerBucket: 256,
    min,
    max,
    ltcHint: null,
  };
}

const samples = noise(96_000);
const analysis = analysisOf(samples);
const deep: View = { startSample: 10_000, samplesPerPixel: 2, widthPx: 800 };

test("samples are wanted once a device column is narrower than a bucket", () => {
  expect(wantsSamples({ ...deep, samplesPerPixel: 255 }, 1, 256)).toBe(true);
  expect(wantsSamples({ ...deep, samplesPerPixel: 256 }, 1, 256)).toBe(false);
  expect(wantsSamples({ ...deep, samplesPerPixel: 400 }, 2, 256)).toBe(true);
});

test("the window read is the view and half as much on each side, inside the file and the cap", () => {
  expect(windowToRead(deep, analysis)).toEqual({ startFrame: 9_200, frames: 3_200 });
  expect(windowToRead({ ...deep, startSample: -500 }, analysis)).toEqual({
    startFrame: 0,
    frames: 1_100 + 2 * 550,
  });
  expect(windowToRead({ ...deep, startSample: 95_000 }, analysis)).toEqual({
    startFrame: 96_000 - 1_000 - 2 * 512,
    frames: 1_000 + 2 * 512,
  });
  expect(windowToRead({ ...deep, startSample: -5_000 }, analysis)).toBeNull();
  const long = { ...analysis, frames: 4_000_000 };
  expect(windowToRead({ startSample: 0, samplesPerPixel: 200, widthPx: 6_000 }, long)).toBeNull();
  expect(windowToRead({ startSample: 0, samplesPerPixel: 200, widthPx: 4_000 }, long)).toEqual({
    startFrame: 0,
    frames: 2 ** 20,
  });
});

test("a window only matches the peaks read from its own place", () => {
  const at = (startFrame: number, length: number) => ({
    startFrame,
    samples: samples.slice(startFrame, startFrame + length),
  });
  expect(checkWindow(at(9_200, 3_200), analysis)).toBe("ok");
  // Only extremes are compared: the first buckets can pass a small shift by chance.
  expect(checkWindow({ ...at(9_200, 3_200), startFrame: 9_200 + 64 }, analysis)).toEqual({
    mismatch: 41,
  });
  expect(checkWindow(at(9_300, 200), analysis)).toBe("unchecked");
  expect(checkWindow({ ...at(0, 1_024), startFrame: 96_000 }, analysis)).toEqual({
    mismatch: 375,
  });
});

test("columns from the window fall on the grid of the peaks", () => {
  const window = { startFrame: 0, samples };
  const view: View = { startSample: 1_024, samplesPerPixel: 512, widthPx: 100 };
  expect(windowColumns(window, view, 1, samples.length)).toEqual(
    peakColumns(buildLevels(analysis), view, 1),
  );
  const fine = windowColumns(window, { ...deep, samplesPerPixel: 4 }, 2, samples.length);
  expect([fine[0], fine[1]]).toEqual([
    Math.min(samples[10_000] ?? 0, samples[10_001] ?? 0),
    Math.max(samples[10_000] ?? 0, samples[10_001] ?? 0),
  ]);
  // A column that starts before the window takes only the samples the window has.
  const before = windowColumns(
    { startFrame: 10_001, samples: samples.slice(10_001) },
    deep,
    1,
    96_000,
  );
  expect([before[0], before[1]]).toEqual([samples[10_001], samples[10_001]]);
  const preRoll = windowColumns(window, { ...deep, startSample: -100 }, 1, samples.length);
  const [first = 0, second = 0] = samples;
  expect([...preRoll.subarray(0, 2), ...preRoll.subarray(98, 102)]).toEqual([
    0,
    0,
    0,
    0,
    Math.min(first, second),
    Math.max(first, second),
  ]);
});

test("each sample of a line sits in the middle of its pixels", () => {
  const view: View = { startSample: 10_000.5, samplesPerPixel: 0.5, widthPx: 10 };
  const line = sampleLine(
    { startFrame: 9_000, samples: samples.slice(9_000, 12_000) },
    view,
    96_000,
  );
  expect(line.stepX).toBe(2);
  expect(line.firstX).toBe(-2);
  expect([...line.values]).toEqual([...samples.slice(9_999, 10_007)]);

  const moves: [string, number, number][] = [];
  const context = {
    fillRect() {},
    rect() {},
    fill() {},
    stroke() {},
    beginPath() {},
    moveTo: (x: number, y: number) => moves.push(["move", x, y]),
    lineTo: (x: number, y: number) => moves.push(["line", x, y]),
  } as unknown as CanvasRenderingContext2D;
  const theme = { background: "", panel: "", border: "", text: "", textDim: "", font: "" };
  paintWaveform(
    context,
    {
      width: 10,
      height: 104,
      pixelRatio: 1,
      columns: new Float32Array(20),
      audioStartX: 0,
      audioEndX: 10,
      color: "red",
      line: { firstX: 1, stepX: 2, values: Float32Array.of(0.5, -1) },
    },
    theme,
  );
  expect(moves).toEqual([
    ["move", 1, 52 - 25],
    ["line", 3, 52 + 50],
  ]);
});

function start(seeded: Float32Array | null) {
  vi.useFakeTimers();
  const backend = new MemoryBackend();
  if (seeded) backend.seedSamples("/music/a.wav", seeded);
  initMediaCache(
    backend,
    createMockTransport(() => 0),
  );
  return backend;
}

async function rest() {
  await act(async () => {
    vi.advanceTimersByTime(80);
  });
}

test("a deep view asks once it rests, and keeps the last two windows", async () => {
  const backend = start(samples);
  const { result, rerender } = renderHook(
    ({ view }: { view: View }) => useSampleWindow("/music/a.wav", [], analysis, view, 1),
    { initialProps: { view: { ...deep, startSample: 0 } } },
  );
  rerender({ view: deep });
  expect(backend.windows()).toEqual([]);
  await rest();
  expect(backend.windows()).toEqual([["/music/a.wav", [], 9_200, 3_200]]);
  expect(result.current?.startFrame).toBe(9_200);
  expect(result.current?.samples).toEqual(samples.slice(9_200, 12_400));

  rerender({ view: { ...deep, startSample: 50_000 } });
  expect(result.current).toBeNull();
  await rest();
  rerender({ view: { ...deep, startSample: 10_100 } });
  expect(result.current?.startFrame).toBe(9_200);
  rerender({ view: { ...deep, samplesPerPixel: 300 } });
  await rest();
  expect(result.current).toBeNull();
  expect(backend.windows()).toHaveLength(2);
});

test("a window that differs from the peaks is never shown and the file is not asked again", async () => {
  const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
  const backend = start(noise(96_000, 11));
  const { result, rerender } = renderHook(
    ({ view }: { view: View }) => useSampleWindow("/music/a.wav", [], analysis, view, 1),
    { initialProps: { view: deep } },
  );
  await rest();
  expect(result.current).toBeNull();
  expect(warn).toHaveBeenCalledOnce();
  rerender({ view: { ...deep, startSample: 50_000 } });
  await rest();
  expect(backend.windows()).toHaveLength(1);
});

test("a file that cannot be read keeps the peaks and is not asked again", async () => {
  const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
  const backend = start(null);
  const { result, rerender } = renderHook(
    ({ view }: { view: View }) => useSampleWindow("/music/a.wav", [], analysis, view, 1),
    { initialProps: { view: deep } },
  );
  await rest();
  expect(result.current).toBeNull();
  expect(warn).toHaveBeenCalledOnce();
  rerender({ view: { ...deep, startSample: 50_000 } });
  await rest();
  expect(backend.windows()).toHaveLength(1);
});

test("a read cancelled by a moving view does not stop the next one", async () => {
  const backend = start(samples);
  const read = backend.readWindow.bind(backend);
  let first = true;
  vi.spyOn(backend, "readWindow").mockImplementation((path, exclude, from, frames, signal) => {
    if (!first) return read(path, exclude, from, frames, signal);
    first = false;
    return new Promise((_, reject) =>
      signal?.addEventListener("abort", () => reject({ code: "cancelled", message: "cancelled" })),
    );
  });
  const { result, rerender } = renderHook(
    ({ view }: { view: View }) => useSampleWindow("/music/a.wav", [], analysis, view, 1),
    { initialProps: { view: deep } },
  );
  await rest();
  rerender({ view: { ...deep, startSample: 50_000 } });
  // The cancelled read settles before the next one is due.
  await act(async () => {});
  await rest();
  expect(result.current?.startFrame).toBe(49_200);
});

test("a third window drops the oldest", async () => {
  const backend = start(samples);
  const { result, rerender } = renderHook(
    ({ view }: { view: View }) => useSampleWindow("/music/a.wav", [], analysis, view, 1),
    { initialProps: { view: deep } },
  );
  for (const startSample of [10_000, 30_000, 50_000, 30_000]) {
    rerender({ view: { ...deep, startSample } });
    await rest();
    expect(result.current?.startFrame).toBe(startSample - 800);
  }
  expect(backend.windows()).toHaveLength(3);
  rerender({ view: deep });
  expect(result.current).toBeNull();
  await rest();
  expect(backend.windows()).toHaveLength(4);
});
