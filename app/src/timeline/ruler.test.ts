import { expect, test } from "vitest";
import type { FrameRate } from "../backend/port";
import { FRAME_RATES, frameAtSample, sampleAtFrame } from "../timecode/timecode";
import { sampleAtX, type View } from "./geometry";
import { rulerTicks } from "./ruler";

const view = (startSample: number, samplesPerPixel: number, widthPx = 800): View => ({
  startSample,
  samplesPerPixel,
  widthPx,
});

const labelled = (rate: FrameRate, offsetFrames: number, at: View) =>
  new Map(
    rulerTicks(at, 48000, rate, offsetFrames)
      .filter((tick) => tick.label !== null)
      .map((tick) => [tick.label, Math.round(tick.x)]),
  );

test("major ticks are at least 90 px apart at every zoom", () => {
  for (const rate of FRAME_RATES) {
    for (const sampleRate of [44100, 48000]) {
      for (const startSeconds of [-3, 58, 86390]) {
        for (let spp = 1; spp <= 100000; spp = Math.ceil(spp * 1.7)) {
          const ticks = rulerTicks(view(startSeconds * sampleRate, spp, 1600), sampleRate, rate, 0);
          const majors = ticks.filter((tick) => tick.major);
          for (let i = 1; i < majors.length; i++) {
            const gap = (majors[i]?.x ?? 0) - (majors[i - 1]?.x ?? 0);
            expect(
              gap,
              `${rate} at ${sampleRate} Hz, ${spp} samples per pixel`,
            ).toBeGreaterThanOrEqual(90);
          }
          expect(ticks.every((tick) => tick.major === (tick.label !== null))).toBe(true);
          expect(ticks.every((tick) => tick.x >= 0 && tick.x <= 1600)).toBe(true);
          expect(ticks.length).toBeLessThan(200);
          if (spp >= 100) expect(majors.length).toBeGreaterThan(0);
        }
      }
    }
  }
});

test("minor ticks split a major step into five or two", () => {
  const ticks = rulerTicks(view(0, 480), 48000, "30", 0);
  const xs = (major: boolean) => ticks.filter((t) => t.major === major).map((t) => Math.round(t.x));
  expect(xs(true)).toEqual([0, 100, 200, 300, 400, 500, 600, 700, 800]);
  expect(xs(false)).toEqual([50, 150, 250, 350, 450, 550, 650, 750]);
  const wide = rulerTicks(view(0, 2400), 48000, "30", 0);
  expect(wide.filter((t) => t.major).map((t) => t.label)).toEqual([
    "00:00:00:00",
    "00:00:05:00",
    "00:00:10:00",
    "00:00:15:00",
    "00:00:20:00",
    "00:00:25:00",
    "00:00:30:00",
    "00:00:35:00",
    "00:00:40:00",
  ]);
  expect(wide.filter((t) => !t.major)).toHaveLength(32);
});

test("labels carry the track offset", () => {
  const labels = labelled("30", 108000, view(0, 480));
  expect(labels.get("01:00:00:00")).toBe(0);
  expect(labels.get("01:00:01:00")).toBe(100);
});

test("labels in the pre-roll count down to the offset", () => {
  const labels = labelled("30", 108000, view(-5 * 48000, 480));
  expect(labels.get("00:59:55:00")).toBe(0);
  expect(labels.get("00:59:59:00")).toBe(400);
  expect(labels.get("01:00:00:00")).toBe(500);
});

test("labels wrap past midnight", () => {
  const labels = labelled("30", 86390 * 30, view(0, 480, 1200));
  expect(labels.get("23:59:59:00")).toBe(900);
  expect(labels.get("00:00:00:00")).toBe(1000);
  expect(labels.get("00:00:01:00")).toBe(1100);
  // Before 00:00:00:00 with no offset, the pre-roll reads as the end of the day.
  expect(labelled("30", 0, view(-2 * 48000, 480)).get("23:59:58:00")).toBe(0);
});

test("drop-frame labels skip the dropped numbers", () => {
  const labels = labelled("29.97", 0, view(55 * 48000, 480, 1000));
  expect(labels.has("00:01:00:00")).toBe(false);
  expect(labels.has("00:00:59:00")).toBe(true);
  expect(labels.has("00:01:00:02")).toBe(true);
  expect(labels.has("00:01:01:00")).toBe(true);
  // Every tenth minute keeps its first two frame numbers.
  expect(labelled("29.97", 0, view(598 * 48000, 480, 1000)).has("00:10:00:00")).toBe(true);
});

test("ticks at 44.1 kHz and 29.97 fall on frame boundaries", () => {
  const at = view(0, 10, 2000);
  const ticks = rulerTicks(at, 44100, "29.97", 0);
  expect(ticks.length).toBeGreaterThanOrEqual(13);
  for (const tick of ticks) {
    const sample = Math.round(sampleAtX(at, tick.x));
    expect(Math.abs(sampleAtX(at, tick.x) - sample)).toBeLessThan(1e-6);
    const frame = frameAtSample(sample, 44100, "29.97");
    expect(sampleAtFrame(frame, 44100, "29.97")).toBe(sample);
  }
});
