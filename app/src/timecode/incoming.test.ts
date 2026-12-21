import { expect, test } from "vitest";
import type { TimecodeInStatus } from "../backend/port";
import { incomingSample } from "./incoming";
import { frameNumberFromTimecode, framesPerDay, sampleAtFrame } from "./timecode";

const status = (patch: Partial<TimecodeInStatus> = {}): TimecodeInStatus => ({
  state: "locked",
  rate: "25",
  timecode: "01:00:10:00",
  problem: null,
  otherTrackId: null,
  ...patch,
});
const track = { frameRate: "25" as const, offsetFrames: 90000 };

test("the incoming timecode less the track's offset is a position in the track", () => {
  // 01:00:10:00 at 25 fps is 250 frames after an offset of 01:00:00:00: 10 s.
  expect(incomingSample(status(), track, 48000)).toBe(480000);
  expect(incomingSample(status({ timecode: "01:00:00:00" }), track, 48000)).toBe(0);
  // Before the offset the position is in the pre-roll, below zero.
  expect(incomingSample(status({ timecode: "00:59:55:00" }), track, 48000)).toBe(-240000);
});

test("it reads drop-frame timecode at the incoming rate", () => {
  const drop = status({ rate: "29.97", timecode: "00:01:00;02" });
  expect(incomingSample(drop, { frameRate: "29.97", offsetFrames: 0 }, 48000)).toBe(
    sampleAtFrame(1800, 48000, "29.97"),
  );
});

test("a different incoming rate is placed by time, not by frame number", () => {
  // 10 s after the start at 30 fps, on a 25 fps track whose offset is 01:00:00:00.
  const at30 = status({ rate: "30", timecode: "01:00:10:00" });
  const sample = incomingSample(at30, track, 48000);
  // 01:00:00:00 at 30 fps is 3600 s; at 25 fps it is also 3600 s: the same second, so 10 s.
  expect(sample).toBe(480000);
});

test("only a locked or freewheeling source gives a position", () => {
  for (const state of ["off", "noSignal", "locking", "stopped"] as const) {
    expect(incomingSample(status({ state }), track, 48000), state).toBeNull();
  }
  expect(incomingSample(status({ state: "freewheel" }), track, 48000)).toBe(480000);
});

test("no timecode, an unreadable one, or one of another track gives none", () => {
  expect(incomingSample(status({ timecode: null }), track, 48000)).toBeNull();
  expect(incomingSample(status({ timecode: "nonsense" }), track, 48000)).toBeNull();
  expect(incomingSample(status({ timecode: "01:00:10:27" }), track, 48000)).toBeNull();
  expect(
    incomingSample(status({ problem: "otherTrack", otherTrackId: "b" }), track, 48000),
  ).toBeNull();
  // A rate mismatch is only a warning: the position is still shown.
  expect(incomingSample(status({ problem: "rateMismatch" }), track, 48000)).toBe(480000);
});

test("without a known incoming rate the track's rate reads the timecode", () => {
  expect(incomingSample(status({ rate: null }), track, 48000)).toBe(480000);
});

test("it crosses midnight the short way, as the core does", () => {
  // A track that starts at 23:59:30:00 is 60 s in at 00:00:30:00.
  const late = { frameRate: "25" as const, offsetFrames: (23 * 3600 + 59 * 60 + 30) * 25 };
  expect(incomingSample(status({ timecode: "00:00:30:00" }), late, 48000)).toBe(60 * 48000);
  // One that starts at 00:00:30:00 is 40 s before its start at 23:59:50:00.
  const early = { frameRate: "25" as const, offsetFrames: 30 * 25 };
  expect(incomingSample(status({ timecode: "23:59:50:00" }), early, 48000)).toBe(-40 * 48000);
});

test("it crosses midnight the short way at 29.97 too", () => {
  const frame = (text: string) => {
    const [h = 0, m = 0, s = 0, f = 0] = text.split(/[:;]/).map(Number);
    const number = frameNumberFromTimecode(
      { hours: h, minutes: m, seconds: s, frames: f },
      "29.97",
    );
    if (!number.ok) throw new Error(text);
    return number.value;
  };
  const late = { frameRate: "29.97" as const, offsetFrames: frame("23:59:30;00") };
  const at = status({ rate: "29.97", timecode: "00:00:30;00" });
  const days = framesPerDay("29.97");
  expect(incomingSample(at, late, 48000)).toBe(
    sampleAtFrame(frame("00:00:30;00") + days - late.offsetFrames, 48000, "29.97"),
  );
});
