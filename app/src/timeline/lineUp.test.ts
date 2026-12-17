import { beforeEach, expect, test } from "vitest";
import { barSpan, draggedOffset, slotView, snapOffset, toggleLineUp, useLineUp } from "./lineUp";

beforeEach(() => useLineUp.setState({ on: false }));

test("toggleLineUp turns the mode on and off", () => {
  toggleLineUp();
  expect(useLineUp.getState().on).toBe(true);
  toggleLineUp();
  expect(useLineUp.getState().on).toBe(false);
});

test("an offset snaps to a frame of the track", () => {
  // 3.075 s at 30 fps is 92.25 frames: frame 92.
  expect(snapOffset(3.075, "30", false)).toBeCloseTo(92 / 30, 9);
  expect(snapOffset(1.01, "25", false)).toBeCloseTo(1, 9);
  // 29.97 drop-frame counts 30000 frames in 1001 s.
  expect(snapOffset(1, "29.97", false)).toBeCloseTo((30 * 1001) / 30000, 9);
  expect(snapOffset(-2.51, "30", false)).toBeCloseTo(-2.5, 9);
});

test("a fine offset moves by the millisecond", () => {
  expect(snapOffset(3.07549, "30", true)).toBeCloseTo(3.075, 9);
  expect(snapOffset(-0.0004, "30", true)).toBe(0);
  expect(Object.is(snapOffset(-0.0004, "30", true), -0)).toBe(false);
});

test("an offset stays within an hour either way", () => {
  expect(snapOffset(5000, "30", false)).toBe(3600);
  expect(snapOffset(-5000, "29.97", true)).toBe(-3600);
});

test("a drag moves the offset by the time under the pointer", () => {
  // 3600 samples a pixel at 48 kHz: 40 px is 3 s.
  expect(draggedOffset(1, 40, 3600, 48000, "30", false)).toBeCloseTo(4, 9);
  expect(draggedOffset(1, -41, 3600, 48000, "30", true)).toBeCloseTo(1 - 3.075, 9);
});

test("a bar runs from its offset for the length of the video, or to the end of the track", () => {
  const view = { startSample: 0, samplesPerPixel: 3600, widthPx: 800 };
  expect(barSpan(view, 48000, 3, 12, 2880000)).toEqual({ left: 40, width: 160 });
  // Not known: to the end of the track, 60 s in.
  expect(barSpan(view, 48000, 3, null, 2880000)).toEqual({ left: 40, width: 760 });
  // Past the end of the track it can still be taken hold of.
  const late = barSpan(view, 48000, 70, null, 2880000);
  expect(late.left).toBeCloseTo(933.33, 1);
  expect(late.width).toBeGreaterThanOrEqual(8);
});

test("a slot's view is the main view moved by its offset, in the slot's own samples", () => {
  const view = { startSample: 96000, samplesPerPixel: 480, widthPx: 800 };
  // Two seconds into a 48 kHz track, a 44.1 kHz file that starts one second late is 1 s in.
  expect(slotView(view, 48000, 1, 44100)).toEqual({
    startSample: 44100,
    samplesPerPixel: 441,
    widthPx: 800,
  });
  expect(slotView(view, 48000, -0.5, 48000).startSample).toBe(120000);
});
