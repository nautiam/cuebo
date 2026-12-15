import type { Cue, FrameRate } from "../backend/port";
import { currentCueIndex, nextCueIndex } from "../document/cueQueries";
import { frameAtSample, sampleAtFrame } from "../timecode/timecode";

export interface Countdown {
  next: { cue: Cue; seconds: number } | null;
  previous: { cue: Cue; seconds: number } | null;
}

/** `cues` in time order; seconds are counted from the playhead itself, not its frame. */
export function countdown(
  cues: readonly Cue[],
  positionSamples: number,
  sampleRate: number,
  rate: FrameRate,
): Countdown {
  const frame = frameAtSample(positionSamples, sampleRate, rate);
  const away = (cue: Cue) =>
    Math.abs(sampleAtFrame(cue.frame, sampleRate, rate) - positionSamples) / sampleRate;
  const next = cues[nextCueIndex(cues, frame)];
  const previous = cues[currentCueIndex(cues, frame)];
  return {
    next: next ? { cue: next, seconds: away(next) } : null,
    previous: previous ? { cue: previous, seconds: away(previous) } : null,
  };
}
