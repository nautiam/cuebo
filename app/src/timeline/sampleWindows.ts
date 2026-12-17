import { useEffect, useState } from "react";
import { type BackendError, MAX_WINDOW_FRAMES, type MediaAnalysis } from "../backend/port";
import { readMediaWindow } from "../project/mediaCache";
import { type View, xAtSample } from "./geometry";

/** Raw samples of the file from `startFrame`, mono as the waveform is. */
export interface SampleWindow {
  startFrame: number;
  samples: Float32Array;
}

const WAIT_MS = 80;
const KEEP = 2;

/** Once a device column is narrower than a bucket of the peaks, the peaks draw steps. */
export function wantsSamples(view: View, pixelRatio: number, framesPerBucket: number): boolean {
  return view.samplesPerPixel / pixelRatio < framesPerBucket;
}

function shownFrames(view: View, frames: number): [from: number, to: number] {
  const from = Math.max(0, Math.floor(view.startSample));
  const to = Math.min(frames, Math.ceil(view.startSample + view.widthPx * view.samplesPerPixel));
  return [from, to];
}

/** The audio shown and half as much again on each side, within the cap; null when too long. */
export function windowToRead(
  view: View,
  analysis: Pick<MediaAnalysis, "frames" | "framesPerBucket">,
): { startFrame: number; frames: number } | null {
  const [from, to] = shownFrames(view, analysis.frames);
  const span = to - from;
  if (span <= 0 || span > MAX_WINDOW_FRAMES) return null;
  // A few buckets at least, so that a narrow view still has whole ones to check.
  const margin = Math.max(Math.ceil(span / 2), 2 * analysis.framesPerBucket);
  const length = Math.min(MAX_WINDOW_FRAMES, span + 2 * margin);
  const startFrame = Math.max(
    0,
    Math.min(from - Math.floor((length - span) / 2), analysis.frames - length),
  );
  return { startFrame, frames: Math.min(length, analysis.frames - startFrame) };
}

export function covers(window: SampleWindow, view: View, frames: number): boolean {
  const [from, to] = shownFrames(view, frames);
  return window.startFrame <= from && window.startFrame + window.samples.length >= to;
}

export type WindowCheck = "ok" | "unchecked" | { mismatch: number };

/**
 * Every whole bucket of the peaks inside the window must have the same extremes. A window read
 * from the wrong place differs there, and is never drawn.
 */
export function checkWindow(
  window: SampleWindow,
  analysis: Pick<MediaAnalysis, "framesPerBucket" | "min" | "max">,
): WindowCheck {
  const size = Math.max(1, analysis.framesPerBucket);
  const first = Math.ceil(window.startFrame / size);
  const last = Math.floor((window.startFrame + window.samples.length) / size);
  if (first >= last) return "unchecked";
  for (let bucket = first; bucket < last; bucket++) {
    const low = analysis.min[bucket];
    const high = analysis.max[bucket];
    if (low === undefined || high === undefined) return { mismatch: bucket };
    let min = Number.POSITIVE_INFINITY;
    let max = Number.NEGATIVE_INFINITY;
    for (let at = bucket * size - window.startFrame, end = at + size; at < end; at++) {
      const value = window.samples[at] ?? 0;
      if (value < min) min = value;
      if (value > max) max = value;
    }
    if (min !== low || max !== high) return { mismatch: bucket };
  }
  return "ok";
}

/** As `peakColumns`, on the same grid of samples, from the window's samples. */
export function windowColumns(
  window: SampleWindow,
  view: View,
  pixelRatio: number,
  frames: number,
): Float32Array {
  const count = Math.ceil(view.widthPx * pixelRatio);
  const span = view.samplesPerPixel / pixelRatio;
  const first = Math.floor(view.startSample / span);
  const columns = new Float32Array(count * 2);
  const lowest = Math.max(0, window.startFrame);
  const highest = Math.min(frames, window.startFrame + window.samples.length);
  for (let i = 0; i < count; i++) {
    const start = Math.floor((first + i) * span);
    const from = Math.max(lowest, start);
    const to = Math.min(highest, Math.max(start + 1, Math.floor((first + i + 1) * span)));
    if (from >= to) continue;
    let min = Number.POSITIVE_INFINITY;
    let max = Number.NEGATIVE_INFINITY;
    for (let at = from; at < to; at++) {
      const value = window.samples[at - window.startFrame] ?? 0;
      if (value < min) min = value;
      if (value > max) max = value;
    }
    columns[i * 2] = min;
    columns[i * 2 + 1] = max;
  }
  return columns;
}

export interface SampleLine {
  /** Where the first value sits, in CSS pixels, and how far apart the next ones are. */
  firstX: number;
  stepX: number;
  values: Float32Array;
}

/** The samples in view and one past each edge, each at the middle of the pixels it spans. */
export function sampleLine(window: SampleWindow, view: View, frames: number): SampleLine {
  const end = view.startSample + view.widthPx * view.samplesPerPixel;
  const from = Math.max(window.startFrame, 0, Math.floor(view.startSample) - 1);
  const to = Math.min(window.startFrame + window.samples.length, frames, Math.ceil(end) + 1);
  return {
    firstX: xAtSample(view, from + 0.5),
    stepX: 1 / view.samplesPerPixel,
    values: window.samples.subarray(
      from - window.startFrame,
      Math.max(from, to) - window.startFrame,
    ),
  };
}

interface Held {
  of: MediaAnalysis;
  windows: SampleWindow[];
  /** After a window that did not match, or an error, the file is not asked again. */
  refused: boolean;
}

/** The raw samples under a deep zoom, read once the view rests; null draws the peaks. */
export function useSampleWindow(
  path: string | null,
  channels: readonly number[] | undefined,
  analysis: MediaAnalysis,
  view: View | null,
  pixelRatio: number,
): SampleWindow | null {
  const [held, setHeld] = useState<Held>({ of: analysis, windows: [], refused: false });
  const current = held.of === analysis ? held : { of: analysis, windows: [], refused: false };
  const deep = view !== null && wantsSamples(view, pixelRatio, analysis.framesPerBucket);
  const shown =
    deep && view
      ? (current.windows.find((one) => covers(one, view, analysis.frames)) ?? null)
      : null;
  const ask =
    deep && view && !shown && !current.refused && path ? windowToRead(view, analysis) : null;
  const askFrom = ask?.startFrame ?? -1;
  const askFrames = ask?.frames ?? 0;
  const channelsText = (channels ?? []).join(",");

  useEffect(() => {
    if (!path || askFrom < 0) return;
    const stop = new AbortController();
    const keep = (update: (held: Held) => Held) =>
      setHeld((old) =>
        update(old.of === analysis ? old : { of: analysis, windows: [], refused: false }),
      );
    const timer = setTimeout(() => {
      const exclude = channelsText === "" ? [] : channelsText.split(",").map(Number);
      readMediaWindow(path, exclude, askFrom, askFrames, stop.signal).then(
        (samples) => {
          const window = { startFrame: askFrom, samples };
          const check = checkWindow(window, analysis);
          if (check === "ok") {
            keep((old) => ({ ...old, windows: [window, ...old.windows].slice(0, KEEP) }));
            return;
          }
          if (check === "unchecked") return;
          console.warn("waveform samples differ from the peaks", path, askFrom, check.mismatch);
          keep((old) => ({ ...old, refused: true }));
        },
        (error: BackendError) => {
          if (error.code === "cancelled") return;
          console.warn("waveform samples", path, error);
          keep((old) => ({ ...old, refused: true }));
        },
      );
    }, WAIT_MS);
    return () => {
      clearTimeout(timer);
      stop.abort();
    };
  }, [path, channelsText, analysis, askFrom, askFrames]);

  return shown;
}
