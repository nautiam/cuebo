import { expect, test } from "vitest";
import { readFixture } from "../test/fixtures";
import {
  exactFps,
  FRAME_RATES,
  formatTimecode,
  frameAtSample,
  frameNumberFromTimecode,
  framesPerDay,
  nominalFps,
  parseTimecode,
  sampleAtFrame,
  timecodeFromFrameNumber,
  wrapFrame,
} from "./timecode";

interface Vectors {
  framesPerDay: number;
  frames: [number, string][];
  invalid: [string, string][];
  frameAtSample: [number, number, number][];
  sampleAtFrame: [number, number, number][];
}

const fixture: Record<string, Vectors> = JSON.parse(readFixture("timecode-vectors.json"));

test("the fixture covers exactly the supported frame rates", () => {
  expect(Object.keys(fixture).sort()).toEqual([...FRAME_RATES].sort());
});

test.each(FRAME_RATES)("%s: every vector in the fixture holds", (rate) => {
  const vectors = fixture[rate];
  if (!vectors) throw new Error(`no vectors for ${rate}`);
  expect(framesPerDay(rate)).toBe(vectors.framesPerDay);

  for (const [n, text] of vectors.frames) {
    expect(formatTimecode(timecodeFromFrameNumber(n, rate)), `frame ${n}`).toBe(text);
    const parsed = parseTimecode(text, rate);
    if (!parsed.ok) throw new Error(`${text} did not parse`);
    expect(frameNumberFromTimecode(parsed.value, rate), text).toEqual({
      ok: true,
      value: wrapFrame(n, rate),
    });
  }
  for (const [text, error] of vectors.invalid) {
    expect(parseTimecode(text, rate), `"${text}"`).toEqual({ ok: false, error });
  }
  for (const [sample, sampleRate, frame] of vectors.frameAtSample) {
    expect(frameAtSample(sample, sampleRate, rate), `sample ${sample} @ ${sampleRate}`).toBe(frame);
  }
  for (const [frame, sampleRate, sample] of vectors.sampleAtFrame) {
    expect(sampleAtFrame(frame, sampleRate, rate), `frame ${frame} @ ${sampleRate}`).toBe(sample);
  }
});

test("nominal and exact rates", () => {
  expect(FRAME_RATES.map(nominalFps)).toEqual([24, 25, 30, 30]);
  expect(exactFps("29.97")).toEqual([30000, 1001]);
  expect(exactFps("25")).toEqual([25, 1]);
});

test("formatTimecode pads every field to two digits", () => {
  expect(formatTimecode({ hours: 1, minutes: 2, seconds: 3, frames: 4 })).toBe("01:02:03:04");
});

test("parseTimecode accepts ; before the frames", () => {
  expect(parseTimecode("01:00:00;02", "29.97")).toEqual({
    ok: true,
    value: { hours: 1, minutes: 0, seconds: 0, frames: 2 },
  });
});

test("parseTimecode ignores surrounding spaces and refuses three-digit fields", () => {
  expect(parseTimecode(" 00:00:01:00 ", "30").ok).toBe(true);
  expect(parseTimecode("000:00:01:00", "30")).toEqual({ ok: false, error: "parse" });
  expect(parseTimecode("00:00:01:00:00", "30")).toEqual({ ok: false, error: "parse" });
});

test("wrapFrame folds negative frames into the day", () => {
  expect(wrapFrame(-1, "30")).toBe(2592000 - 1);
  expect(wrapFrame(2592000, "30")).toBe(0);
});
