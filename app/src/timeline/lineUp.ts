import { create } from "zustand";
import type { FrameRate } from "../backend/port";
import { MAX_VIDEO_OFFSET_SECONDS } from "../document/model";
import { exactFps } from "../timecode/timecode";
import { type View, xAtSample } from "./geometry";

/** Media Line-Up: lanes under the waveform to line Media 2 and 3 up with the music. Not saved. */
export const useLineUp = create<{ on: boolean }>(() => ({ on: false }));

export function toggleLineUp(): void {
  useLineUp.setState((state) => ({ on: !state.on }));
}

/** Narrow enough to see where it starts, wide enough to take hold of. */
const MIN_BAR_PX = 8;

const clamp = (seconds: number) =>
  Math.min(MAX_VIDEO_OFFSET_SECONDS, Math.max(-MAX_VIDEO_OFFSET_SECONDS, seconds));

/** On a frame of the track, or with `fine` on the millisecond; within an hour either way. */
export function snapOffset(seconds: number, rate: FrameRate, fine: boolean): number {
  let snapped: number;
  if (fine) {
    snapped = Math.round(seconds * 1000) / 1000;
  } else {
    const [frames, per] = exactFps(rate);
    snapped = (Math.round((seconds * frames) / per) * per) / frames;
  }
  // Rounding a small negative gives -0, which would read "-0" in the dialog.
  return clamp(snapped) || 0;
}

export function draggedOffset(
  startSeconds: number,
  movedPx: number,
  samplesPerPixel: number,
  sampleRate: number,
  rate: FrameRate,
  fine: boolean,
): number {
  return snapOffset(startSeconds + (movedPx * samplesPerPixel) / sampleRate, rate, fine);
}

/** Where a video's bar is drawn, in pixels; with no length known it runs to the track's end. */
export function barSpan(
  view: View,
  sampleRate: number,
  offsetSeconds: number,
  durationSeconds: number | null,
  lastSample: number,
): { left: number; width: number } {
  // Browsers clamp a CSS length near 33.5M px, which a deep zoom passes: cut off out of sight.
  const inReach = (x: number) => Math.min(2 * view.widthPx, Math.max(-view.widthPx, x));
  const left = inReach(xAtSample(view, offsetSeconds * sampleRate));
  const end = inReach(
    durationSeconds === null
      ? xAtSample(view, lastSample)
      : xAtSample(view, (offsetSeconds + durationSeconds) * sampleRate),
  );
  return { left, width: Math.max(end - left, MIN_BAR_PX) };
}

export function slotView(
  view: View,
  sampleRate: number,
  offsetSeconds: number,
  slotRate: number,
): View {
  const scale = slotRate / sampleRate;
  return {
    ...view,
    startSample: (view.startSample / sampleRate - offsetSeconds) * slotRate,
    samplesPerPixel: view.samplesPerPixel * scale,
  };
}
