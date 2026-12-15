import type { FrameRate } from "../backend/port";
import {
  exactFps,
  floorDiv,
  formatTimecode,
  frameAtSample,
  frameNumberFromTimecode,
  framesPerDay,
  nominalFps,
  sampleAtFrame,
  timecodeFromFrameNumber,
} from "../timecode/timecode";
import { sampleAtX, type View, xAtSample } from "./geometry";

export interface Tick {
  x: number;
  major: boolean;
  label: string | null;
}

export const MIN_LABEL_GAP_PX = 90;

// Ticks are laid out on the numbers a timecode shows (hours, minutes, seconds, frames counted
// as if no frame number were ever dropped), so that drop-frame labels still end in :00.
function shownNumber(frame: number, rate: FrameRate): number {
  const perDay = framesPerDay(rate);
  const day = floorDiv(frame, perDay);
  const tc = timecodeFromFrameNumber(frame - day * perDay, rate);
  const fps = nominalFps(rate);
  return (day * 86400 + (tc.hours * 60 + tc.minutes) * 60 + tc.seconds) * fps + tc.frames;
}

function frameShowing(number: number, rate: FrameRate): number {
  const fps = nominalFps(rate);
  const perDay = 86400 * fps;
  const day = floorDiv(number, perDay);
  const rest = number - day * perDay;
  let frames = rest % fps;
  const totalSeconds = (rest - frames) / fps;
  const seconds = totalSeconds % 60;
  const minutes = Math.floor(totalSeconds / 60) % 60;
  const hours = Math.floor(totalSeconds / 3600);
  // A number that drop-frame skips stands for the first frame of that minute.
  if (rate === "29.97" && seconds === 0 && frames < 2 && minutes % 10 !== 0) frames = 2;
  const frame = frameNumberFromTimecode({ hours, minutes, seconds, frames }, rate);
  return day * framesPerDay(rate) + (frame.ok ? frame.value : 0);
}

interface Step {
  major: number;
  minor: number;
}

function steps(rate: FrameRate): Step[] {
  const fps = nominalFps(rate);
  const second = { major: fps, minor: fps % 2 === 0 ? fps / 2 : fps / 5 };
  const fifths = [5, 10].flatMap((n) => [n * fps, n * 60 * fps]);
  const halves = [30 * fps, 60 * fps, 1800 * fps];
  const list: Step[] = [
    { major: 1, minor: 1 },
    { major: 5, minor: 1 },
    { major: 10, minor: 2 },
    second,
    ...fifths.map((major) => ({ major, minor: major / 5 })),
    ...halves.map((major) => ({ major, minor: major / 2 })),
  ];
  for (let hours = 1; hours <= 16; hours *= 2) {
    list.push({ major: hours * 3600 * fps, minor: hours * 1800 * fps });
  }
  return list.sort((a, b) => a.major - b.major);
}

function chooseStep(rate: FrameRate, pxPerFrame: number, samplesPerPixel: number): Step {
  // Tick positions are whole samples, which can pull two ticks one sample closer.
  const needed = MIN_LABEL_GAP_PX + 1 / samplesPerPixel;
  const all = steps(rate);
  const fits = all.find(({ major }) => {
    // Drop-frame shortens a step by two frames for each minute boundary inside it.
    const dropped = rate === "29.97" && major > 1 ? 2 * Math.ceil(major / 1800) : 0;
    return (major - dropped) * pxPerFrame >= needed;
  });
  return fits ?? (all.at(-1) as Step);
}

/** Ticks for the visible part of a track; labels are the track's timecode, offset included. */
export function rulerTicks(
  view: View,
  sampleRate: number,
  rate: FrameRate,
  offsetFrames: number,
): Tick[] {
  if (view.widthPx <= 0) return [];
  const [num, den] = exactFps(rate);
  const pxPerFrame = (sampleRate * den) / num / view.samplesPerPixel;
  const { major, minor } = chooseStep(rate, pxPerFrame, view.samplesPerPixel);

  const firstFrame = frameAtSample(Math.floor(view.startSample), sampleRate, rate) + offsetFrames;
  const lastSample = Math.ceil(sampleAtX(view, view.widthPx));
  const lastFrame = frameAtSample(lastSample, sampleRate, rate) + offsetFrames + 2;
  const end = shownNumber(lastFrame, rate);

  const ticks: Tick[] = [];
  let previous: number | null = null;
  for (let n = floorDiv(shownNumber(firstFrame, rate), minor) * minor; n <= end; n += minor) {
    const frame = frameShowing(n, rate);
    if (frame === previous) continue;
    previous = frame;
    const x = xAtSample(view, sampleAtFrame(frame - offsetFrames, sampleRate, rate));
    if (x < 0 || x > view.widthPx) continue;
    const isMajor = n % major === 0;
    ticks.push({
      x,
      major: isMajor,
      label: isMajor ? formatTimecode(timecodeFromFrameNumber(frame, rate)) : null,
    });
  }
  return ticks;
}
