import { expect, test } from "vitest";
import { cueOf, songProject } from "../test/cues";
import { countdown } from "./countdown";

const doc = songProject();
const at = (...frames: number[]) => frames.map((frame, index) => cueOf(doc, `c${index}`, frame));
const ids = (result: ReturnType<typeof countdown>) => ({
  next: result.next?.cue.id ?? null,
  previous: result.previous?.cue.id ?? null,
});

test("on the first sample of a cue's frame that cue is the previous one, 0 s away", () => {
  const result = countdown(at(30, 60), 48000, 48000, "30");
  expect(ids(result)).toEqual({ next: "c1", previous: "c0" });
  expect(result.previous?.seconds).toBe(0);
  expect(result.next?.seconds).toBe(1);
});

test("one frame before a cue, the cue is next and one frame away", () => {
  const result = countdown(at(30, 60), 46400, 48000, "30");
  expect(ids(result)).toEqual({ next: "c0", previous: null });
  expect(result.next?.seconds).toBeCloseTo(1 / 30, 12);
});

test("one sample before a cue's frame, the cue is still next", () => {
  const result = countdown(at(30), 47999, 48000, "30");
  expect(ids(result)).toEqual({ next: "c0", previous: null });
  expect(result.next?.seconds).toBe(1 / 48000);
});

test("inside a cue's frame the time since it counts from the playhead, not the frame", () => {
  const result = countdown(at(30), 48800, 48000, "30");
  expect(result.previous?.seconds).toBeCloseTo(800 / 48000, 12);
});

test("after the last cue there is no next cue", () => {
  const result = countdown(at(30, 60), 48000 * 5, 48000, "30");
  expect(ids(result)).toEqual({ next: null, previous: "c1" });
  expect(result.previous?.seconds).toBe(3);
});

test("a track with no cue has neither", () => {
  expect(countdown([], 48000, 48000, "30")).toEqual({ next: null, previous: null });
});

test("in the pre-roll, before the track starts, the first cue is next", () => {
  const result = countdown(at(0), -24000, 48000, "30");
  expect(ids(result)).toEqual({ next: "c0", previous: null });
  expect(result.next?.seconds).toBe(0.5);
});

test("of cues on one frame, the last in list order is the previous one", () => {
  const cues = [cueOf(doc, "a", 30), cueOf(doc, "b", 30, 1)];
  expect(ids(countdown(cues, 48000, 48000, "30"))).toEqual({ next: null, previous: "b" });
});

test("of cues on one frame ahead, the first in list order is next", () => {
  const cues = [cueOf(doc, "a", 30), cueOf(doc, "b", 30, 1)];
  expect(ids(countdown(cues, 0, 48000, "30"))).toEqual({ next: "a", previous: null });
});

// At 29.97 fps a frame is 1601.6 samples at 48 kHz, so frame 1 starts on sample 1602.
test("at 29.97 fps the cue's frame starts on its first whole sample", () => {
  const before = countdown(at(1), 1601, 48000, "29.97");
  expect(ids(before)).toEqual({ next: "c0", previous: null });
  expect(before.next?.seconds).toBe(1 / 48000);
  const on = countdown(at(1), 1602, 48000, "29.97");
  expect(ids(on)).toEqual({ next: null, previous: "c0" });
  expect(on.previous?.seconds).toBe(0);
});

test("at 29.97 fps a cue an hour of drop-frame timecode in is counted in real seconds", () => {
  // 107892 frames, one drop-frame hour, last 107892 × 1001 / 30000 s.
  const result = countdown(at(107892), 0, 48000, "29.97");
  expect(result.next?.seconds).toBeCloseTo(3599.9964, 4);
});
