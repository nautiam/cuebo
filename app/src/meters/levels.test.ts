import { expect, test } from "vitest";
import {
  FALL_DB_PER_SECOND,
  HOLD_MS,
  METER_FLOOR_DB,
  METER_TICKS_DB,
  meterFraction,
  resetClip,
  step,
  toDb,
} from "./levels";

test("a linear peak reads in dBFS, and silence is minus infinity", () => {
  expect(toDb(1)).toBe(0);
  expect(toDb(0.5)).toBeCloseTo(-6.02, 2);
  expect(toDb(0)).toBe(Number.NEGATIVE_INFINITY);
  expect(toDb(-0.1)).toBe(Number.NEGATIVE_INFINITY);
  expect(toDb(Number.NaN)).toBe(Number.NEGATIVE_INFINITY);
});

test("the scale runs from −60 to 0 dBFS, with marks at −18, −6 and 0", () => {
  expect(METER_FLOOR_DB).toBe(-60);
  expect(METER_TICKS_DB).toEqual([-18, -6, 0]);
  expect(meterFraction(0)).toBe(1);
  expect(meterFraction(-30)).toBe(0.5);
  expect(meterFraction(-80)).toBe(0);
  expect(meterFraction(Number.NEGATIVE_INFINITY)).toBe(0);
  expect(meterFraction(3)).toBe(1);
});

test("the peak is held 1.5 s, then falls 20 dB a second", () => {
  expect(HOLD_MS).toBe(1500);
  expect(FALL_DB_PER_SECOND).toBe(20);
  let state = step([], [0.5], 0);
  const top = toDb(0.5);
  expect(state[0]?.level).toBeCloseTo(top, 6);
  expect(state[0]?.hold).toBeCloseTo(top, 6);
  // Silence: the bar falls at once, the mark waits.
  state = step(state, [0], 1000);
  expect(state[0]?.level).toBeCloseTo(top - 20, 6);
  expect(state[0]?.hold).toBeCloseTo(top, 6);
  state = step(state, [0], 1500);
  expect(state[0]?.hold).toBeCloseTo(top, 6);
  state = step(state, [0], 2000);
  expect(state[0]?.hold).toBeCloseTo(top - 10, 6);
  // A louder peak takes the mark up again and starts its wait over.
  state = step(state, [1], 2100);
  expect(state[0]?.hold).toBe(0);
  state = step(state, [0.1], 3500);
  expect(state[0]?.hold).toBe(0);
});

test("a channel that goes silent, as LTC turned off, is at minus infinity after the hold and the fall", () => {
  let state = step([], [0.25], 0);
  // From −12 dB it takes 1.5 s held, then 48/20 s to pass −60.
  const gone = HOLD_MS + ((toDb(0.25) - METER_FLOOR_DB) / FALL_DB_PER_SECOND) * 1000;
  state = step(state, [0], gone - 50);
  expect(state[0]?.hold).toBeGreaterThan(METER_FLOOR_DB);
  state = step(state, [0], gone + 1);
  expect(state[0]?.level).toBe(Number.NEGATIVE_INFINITY);
  expect(state[0]?.hold).toBe(Number.NEGATIVE_INFINITY);
});

test("a peak of 1 or more is a clip, kept until it is cleared", () => {
  let state = step([], [0.9, 1], 0);
  expect(state.map((one) => one.clipped)).toEqual([false, true]);
  state = step(state, [0, 0], 5000);
  expect(state[1]?.clipped).toBe(true);
  expect(resetClip(state).map((one) => one.clipped)).toEqual([false, false]);
  expect(resetClip(step([], [1.2, 1], 0), 0).map((one) => one.clipped)).toEqual([false, true]);
});

test("the number of channels follows the peaks", () => {
  let state = step([], [0.5, 0.5], 0);
  state = step(state, [0.5, 0.5, 0.5, 0.5], 10);
  expect(state).toHaveLength(4);
  expect(state[3]?.level).toBeCloseTo(toDb(0.5), 6);
  state = step(state, [0.5], 20);
  expect(state).toHaveLength(1);
});
