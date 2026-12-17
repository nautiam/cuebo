import { expect, test } from "vitest";
import type { MediaAnalysis } from "../backend/port";
import { buildLevels, columnPeak, peakColumns } from "./peaks";

function analysis(max: number[]): MediaAnalysis {
  return {
    sampleRate: 48000,
    channels: 2,
    frames: max.length * 256,
    framesPerBucket: 256,
    min: Float32Array.from(max, (value) => -value / 2),
    max: Float32Array.from(max),
    ltcHint: null,
  };
}

const peaks = [0.1, 0.2, 0.9, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.05];

function expectPeak(actual: [number, number], min: number, max: number) {
  expect(actual[0]).toBeCloseTo(min, 6);
  expect(actual[1]).toBeCloseTo(max, 6);
}

test("a column spanning many buckets takes their overall min and max", () => {
  const levels = buildLevels(analysis(peaks));
  expectPeak(columnPeak(levels, 256, 256 * 9), -0.45, 0.9);
  expectPeak(columnPeak(levels, 256 * 3, 256 * 9), -0.4, 0.8);
  expectPeak(columnPeak(levels, 0, 256 * 10), -0.45, 0.9);
});

test("a column inside one bucket takes that bucket", () => {
  const levels = buildLevels(analysis(peaks));
  expectPeak(columnPeak(levels, 256 * 2 + 10, 256 * 2 + 20), -0.45, 0.9);
  expectPeak(columnPeak(levels, 256 * 9, 256 * 9 + 1), -0.025, 0.05);
});

test("levels shrink by four until one bucket remains", () => {
  const many = Array.from({ length: 1000 }, (_, i) => (i === 613 ? 1 : 0.25));
  const { levels } = buildLevels(analysis(many));
  expect(levels.map((level) => level.max.length)).toEqual([1000, 250, 63, 16, 4, 1]);
  expect(levels.map((level) => level.framesPerBucket)).toEqual([
    256, 1024, 4096, 16384, 65536, 262144,
  ]);
  expect(levels.at(-1)?.max[0]).toBe(1);
  expect(levels.at(-1)?.min[0]).toBe(-0.5);
  expect(levels[1]?.max[153]).toBe(1);
  expect(levels[1]?.max[152]).toBe(0.25);
});

test("a column outside the audio is silent", () => {
  const levels = buildLevels(analysis(peaks));
  expect(columnPeak(levels, -500, -100)).toEqual([0, 0]);
  expect(columnPeak(levels, 2560, 2700)).toEqual([0, 0]);
  expectPeak(columnPeak(levels, -100, 10), -0.05, 0.1);
  expect(columnPeak(buildLevels(analysis([])), 0, 100)).toEqual([0, 0]);
});

test("columns stay the same while the view scrolls by part of a pixel", () => {
  const many = Array.from({ length: 400 }, (_, i) => ((i * 37) % 100) / 100);
  const levels = buildLevels(analysis(many));
  const at = (startSample: number) =>
    peakColumns(levels, { startSample, samplesPerPixel: 100, widthPx: 50 }, 1);
  const base = at(1000);
  expect(base).toHaveLength(100);
  expect(at(1030)).toEqual(base);
  expect(at(1100).slice(0, 98)).toEqual(base.slice(2, 100));
  // Two device pixels per CSS pixel make twice the columns.
  expect(
    peakColumns(levels, { startSample: 1000, samplesPerPixel: 100, widthPx: 50 }, 2),
  ).toHaveLength(200);
});
