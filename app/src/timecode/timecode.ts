import type { FrameRate } from "../backend/port";

export interface Timecode {
  hours: number;
  minutes: number;
  seconds: number;
  frames: number;
}

export type TimecodeError = "outOfRange" | "droppedFrame" | "parse";
export type Result<T> = { ok: true; value: T } | { ok: false; error: TimecodeError };

export const FRAME_RATES: readonly FrameRate[] = ["24", "25", "29.97", "30"];

const DF_FRAMES_PER_10_MIN = 17982;
const DF_FRAMES_PER_DROPPED_MIN = 1798;

// Math.floor(a / b) rounds in floating point; this stays exact for safe integers.
export function floorDiv(a: number, b: number): number {
  return (a - mod(a, b)) / b;
}

function mod(a: number, b: number): number {
  return ((a % b) + b) % b;
}

export function nominalFps(rate: FrameRate): number {
  return rate === "24" ? 24 : rate === "25" ? 25 : 30;
}

export function exactFps(rate: FrameRate): [frames: number, seconds: number] {
  return rate === "29.97" ? [30000, 1001] : [nominalFps(rate), 1];
}

export function framesPerDay(rate: FrameRate): number {
  return rate === "29.97" ? DF_FRAMES_PER_10_MIN * 6 * 24 : nominalFps(rate) * 86400;
}

export function wrapFrame(frame: number, rate: FrameRate): number {
  return mod(frame, framesPerDay(rate));
}

export function timecodeFromFrameNumber(n: number, rate: FrameRate): Timecode {
  const frame = wrapFrame(n, rate);
  const fps = nominalFps(rate);
  let display = frame;
  if (rate === "29.97") {
    const blocks = floorDiv(frame, DF_FRAMES_PER_10_MIN);
    const rest = frame % DF_FRAMES_PER_10_MIN;
    const firstMinute = fps * 60;
    const droppedInBlock =
      rest < firstMinute ? 0 : 2 * (1 + floorDiv(rest - firstMinute, DF_FRAMES_PER_DROPPED_MIN));
    display = frame + 18 * blocks + droppedInBlock;
  }
  return {
    hours: floorDiv(display, fps * 3600),
    minutes: floorDiv(display, fps * 60) % 60,
    seconds: floorDiv(display, fps) % 60,
    frames: display % fps,
  };
}

export function frameNumberFromTimecode(tc: Timecode, rate: FrameRate): Result<number> {
  const fps = nominalFps(rate);
  const { hours: h, minutes: m, seconds: s, frames: f } = tc;
  const fields = [h, m, s, f];
  if (
    fields.some((v) => !Number.isInteger(v) || v < 0) ||
    h >= 24 ||
    m >= 60 ||
    s >= 60 ||
    f >= fps
  ) {
    return { ok: false, error: "outOfRange" };
  }
  const display = ((h * 60 + m) * 60 + s) * fps + f;
  if (rate !== "29.97") return { ok: true, value: display };
  if (s === 0 && f < 2 && m % 10 !== 0) return { ok: false, error: "droppedFrame" };
  const totalMinutes = h * 60 + m;
  return { ok: true, value: display - 2 * (totalMinutes - floorDiv(totalMinutes, 10)) };
}

export function parseTimecode(text: string, rate: FrameRate): Result<Timecode> {
  const parts = text.trim().split(/[:;]/);
  if (parts.length !== 4 || parts.some((part) => !/^\d{1,2}$/.test(part))) {
    return { ok: false, error: "parse" };
  }
  const [hours, minutes, seconds, frames] = parts.map(Number) as [number, number, number, number];
  const tc = { hours, minutes, seconds, frames };
  const checked = frameNumberFromTimecode(tc, rate);
  return checked.ok ? { ok: true, value: tc } : checked;
}

export function formatTimecode(tc: Timecode): string {
  return [tc.hours, tc.minutes, tc.seconds, tc.frames]
    .map((v) => String(v).padStart(2, "0"))
    .join(":");
}

export function frameAtSample(sample: number, sampleRate: number, rate: FrameRate): number {
  const [num, den] = exactFps(rate);
  return floorDiv(sample * num, den * sampleRate);
}

export function sampleAtFrame(frame: number, sampleRate: number, rate: FrameRate): number {
  const [num, den] = exactFps(rate);
  return -floorDiv(-frame * den * sampleRate, num);
}

/** The first sample of the frame boundary nearest to a sample position. */
export function nearestFrameSample(sample: number, sampleRate: number, rate: FrameRate): number {
  const [num, den] = exactFps(rate);
  const frame = floorDiv(2 * sample * num + den * sampleRate, 2 * den * sampleRate);
  return sampleAtFrame(frame, sampleRate, rate);
}
