import { expect, test } from "vitest";
import {
  correction,
  DRIFT_SEEK_SECONDS,
  DRIFT_STREAK,
  DRIFT_TOLERATED_SECONDS,
  type VideoClockInput,
  videoTarget,
} from "./clock";

const RATE = 48000;
// Seconds of music; the track is 100 s long unless a test says otherwise.
const TRACK = 100;

function input(seconds: number, patch: Partial<VideoClockInput> = {}): VideoClockInput {
  return {
    status: "playing",
    positionSamples: Math.round(seconds * RATE),
    sampleRate: RATE,
    heardAtMs: 1_000_000,
    receivedAtMs: 1_000_000,
    ...patch,
  };
}

const target = (state: VideoClockInput, nowMs: number, offset = 0, video: number | null = 60) =>
  videoTarget(state, nowMs, offset, video, TRACK);

test("the named limits are the ones of the plan", () => {
  expect(DRIFT_TOLERATED_SECONDS).toBe(0.04);
  expect(DRIFT_SEEK_SECONDS).toBe(0.08);
  expect(DRIFT_STREAK).toBe(5);
});

test("playing: the position moves on from when the engine heard it", () => {
  expect(target(input(10), 1_000_500)).toEqual({ kind: "frame", seconds: 10.5, playing: true });
});

test("paused: the position stays where it was heard", () => {
  const paused = input(10, { status: "paused" });
  expect(target(paused, 1_005_000)).toEqual({ kind: "frame", seconds: 10, playing: false });
});

test("the pre-roll is black", () => {
  expect(target(input(-2, { status: "paused" }), 1_000_000)).toEqual({ kind: "black" });
  expect(target(input(-2), 1_000_500)).toEqual({ kind: "black" });
});

test("a positive offset keeps the video black until it starts, then counts from its start", () => {
  expect(target(input(3), 1_000_000, 5)).toEqual({ kind: "black" });
  expect(target(input(5), 1_000_000, 5)).toEqual({ kind: "frame", seconds: 0, playing: true });
  expect(target(input(8), 1_000_000, 5)).toEqual({ kind: "frame", seconds: 3, playing: true });
});

test("a negative offset starts the video inside its file", () => {
  expect(target(input(0), 1_000_000, -4)).toEqual({ kind: "frame", seconds: 4, playing: true });
});

test("a video shorter than the music holds its last frame", () => {
  expect(target(input(70), 1_000_000, 0, 60)).toEqual({
    kind: "frame",
    seconds: 59.999,
    playing: false,
  });
});

test("a video longer than the music stops where the music ends", () => {
  const end = input(TRACK, { status: "paused" });
  expect(target(end, 1_000_000, 0, 200)).toEqual({ kind: "frame", seconds: 100, playing: false });
  // Playing past the end, as when the report is late, does not run on.
  expect(target(input(99.9), 1_001_000, 0, 200)).toEqual({
    kind: "frame",
    seconds: 100,
    playing: false,
  });
});

test("with a playing state the target is the same wherever the Chase jumped", () => {
  const jumped = input(10, { heardAtMs: 2_000_000, receivedAtMs: 2_000_000 });
  expect(target(jumped, 2_000_000)).toEqual({ kind: "frame", seconds: 10, playing: true });
});

test("without heardAtMs the time of arrival is used in the same way", () => {
  const late = input(10, { heardAtMs: null, receivedAtMs: 1_000_000 });
  expect(target(late, 1_000_250)).toEqual({ kind: "frame", seconds: 10.25, playing: true });
  const still = input(10, { heardAtMs: null, status: "paused" });
  expect(target(still, 1_900_000)).toEqual({ kind: "frame", seconds: 10, playing: false });
});

test("heardAtMs wins over the time of arrival", () => {
  const state = input(10, { heardAtMs: 1_000_000, receivedAtMs: 1_000_100 });
  expect(target(state, 1_000_200)).toEqual({ kind: "frame", seconds: 10.2, playing: true });
});

test("an unknown video length does not hold the last frame", () => {
  expect(target(input(70), 1_000_000, 0, null)).toEqual({
    kind: "frame",
    seconds: 70,
    playing: true,
  });
});

test("stopped at 0 with offset 0 is black", () => {
  expect(target(input(0, { status: "stopped" }), 1_000_000, 0)).toEqual({ kind: "black" });
});

test("stopped at 0 with a negative offset shows the frame the music starts on", () => {
  expect(target(input(0, { status: "stopped" }), 1_000_000, -4)).toEqual({
    kind: "frame",
    seconds: 4,
    playing: false,
  });
  expect(target(input(0, { status: "stopped" }), 1_000_000, 3)).toEqual({ kind: "black" });
});

test("no sample rate or a position that is not a number is black, never a bad seek", () => {
  expect(target(input(5, { sampleRate: 0 }), 1_000_000, 0)).toEqual({ kind: "black" });
  expect(target(input(5, { positionSamples: Number.NaN }), 1_000_000, 0)).toEqual({
    kind: "black",
  });
  expect(target(input(5, { heardAtMs: Number.POSITIVE_INFINITY }), 1_000_000, 0)).toEqual({
    kind: "black",
  });
});

test("a position exactly at the offset is the first frame", () => {
  expect(target(input(5, { status: "paused" }), 1_000_000, 5)).toEqual({
    kind: "frame",
    seconds: 0,
    playing: false,
  });
});

const playing = { kind: "frame", seconds: 10, playing: true } as const;
const held = { kind: "frame", seconds: 10, playing: false } as const;

test("playing and 0.1 s off: seek to the target and start the count again", () => {
  expect(correction(playing, 10.1, false, 3)).toEqual({ seek: 10, streak: 0 });
  expect(correction(playing, 9.9, false, 0)).toEqual({ seek: 10, streak: 0 });
});

test("playing and 0.03 s off: left alone", () => {
  expect(correction(playing, 10.03, false, 0)).toEqual({ streak: 0 });
});

test("0.06 s off counts, and the fifth time in a row seeks", () => {
  let streak = 0;
  for (let call = 1; call < DRIFT_STREAK; call++) {
    const step = correction(playing, 10.06, false, streak);
    expect(step).toEqual({ streak: call });
    streak = step.streak;
  }
  expect(correction(playing, 10.06, false, streak)).toEqual({ seek: 10, streak: 0 });
});

test("a call within tolerance breaks the run", () => {
  expect(correction(playing, 10.01, false, 4)).toEqual({ streak: 0 });
});

test("stopped: seek to the exact frame, and stay paused", () => {
  expect(correction(held, 12, true, 0)).toEqual({ seek: 10, streak: 0 });
  expect(correction(held, 10, true, 0)).toEqual({ streak: 0 });
  expect(correction(held, 10, false, 0)).toEqual({ play: false, streak: 0 });
});

test("a Chase jump of 10 s seeks at once", () => {
  expect(correction(playing, 0, false, 0)).toEqual({ seek: 10, streak: 0 });
});

test("a paused video that should play is started, and moved when far", () => {
  expect(correction(playing, 10, true, 0)).toEqual({ play: true, streak: 0 });
  expect(correction(playing, 3, true, 0)).toEqual({ seek: 10, play: true, streak: 0 });
});

test("black stops a playing video and counts nothing", () => {
  expect(correction({ kind: "black" }, 5, false, 3)).toEqual({ play: false, streak: 0 });
  expect(correction({ kind: "black" }, 5, true, 3)).toEqual({ streak: 0 });
});

const T0 = 1_000_000;

/**
 * A video at `from` seconds, moved every 10 ms towards what `report` says at that moment.
 * Returns where it was at each step, and how often it was sought.
 */
function follow(from: number, paused: boolean, report: (ms: number) => VideoClockInput) {
  const video = { at: from, paused, streak: 0 };
  const seen: { ms: number; at: number; paused: boolean }[] = [];
  let seeks = 0;
  for (let ms = 0; ms <= 600; ms += 10) {
    if (ms > 0 && !video.paused) video.at += 0.01;
    const step = correction(target(report(ms), T0 + ms), video.at, video.paused, video.streak);
    if (step.seek !== undefined) {
      video.at = step.seek;
      seeks += 1;
    }
    if (step.play !== undefined) video.paused = !step.play;
    video.streak = step.streak;
    seen.push({ ms, at: video.at, paused: video.paused });
  }
  return { seen, seeks };
}

const backwards = (seen: { at: number }[]) =>
  seen.some(({ at }, index) => index > 0 && at < (seen[index - 1]?.at ?? 0) - 1e-6);

test("a report of what is rendered but not heard yet leaves a playing video alone", () => {
  // As after a change that moves no music, with 100 ms of latency.
  const { seen, seeks } = follow(10, false, (ms) =>
    ms >= 100 && ms < 150 ? input(10.2, { heardAtMs: T0 + 200 }) : input(10, { heardAtMs: T0 }),
  );
  expect(seeks).toBe(0);
  for (const { ms, at, paused } of seen) {
    expect(paused).toBe(false);
    expect(at).toBeCloseTo(10 + ms / 1000, 3);
  }
});

test.each([0.1, 0.5, -0.1, -0.5])(
  "a chase that moves playing music by %s s neither shows a later place first nor is late",
  (moved) => {
    // Sought at 100 ms, heard 100 ms later; the line before plays until then.
    const { seen } = follow(10, false, (ms) =>
      ms < 100 ? input(10) : input(10.2 + moved, { heardAtMs: T0 + 200 }),
    );
    for (const { ms, at } of seen) {
      const before = 10 + ms / 1000;
      const after = before + moved;
      if (ms > 200) expect(at).toBeCloseTo(after, 2);
      expect(at).toBeGreaterThan(Math.min(before, after) - 0.011);
      expect(at).toBeLessThan(Math.max(before, after) + 0.011);
    }
  },
);

test("a video does not go back when its music begins later than Play", () => {
  const { seen, seeks } = follow(10, true, () => input(10, { heardAtMs: T0 + 150 }));
  expect(seeks).toBe(0);
  for (const { ms, at } of seen) expect(at).toBeCloseTo(10 + Math.max(0, ms - 150) / 1000, 1);
  expect(seen.at(-1)?.at).toBeCloseTo(10.45, 2);
});

test.each([0, 50])("a video waits while the device stands, told %s ms late", (late) => {
  // From 100 ms on every report puts the return 100 ms later, until it comes back at 400 ms.
  const { seen } = follow(10, false, (ms) =>
    ms < 100 + late ? input(10) : input(10.1, { heardAtMs: T0 + Math.min(ms + 100, 400) }),
  );
  expect(backwards(seen)).toBe(false);
  expect(seen.at(-1)?.at).toBeCloseTo(10.3, 1);
});
