import type { Cue, CueType, FrameRate } from "../backend/port";
import { fadeFrames } from "../document/cueQueries";
import { exactFps, sampleAtFrame } from "../timecode/timecode";
import { type View, xAtSample } from "./geometry";

export interface Marker {
  cue: Cue;
  x: number;
  fadeWidthPx: number;
  color: string;
  selected: boolean;
  locked: boolean;
}

/** How far past the edges a marker is still drawn, so a pin half in view is not cut off. */
export const MARKER_MARGIN_PX = 24;

/** `cues` in time order, as trackCues returns them. */
export function markers(
  cues: readonly Cue[],
  types: readonly CueType[],
  view: View,
  sampleRate: number,
  rate: FrameRate,
  selected: readonly string[],
): Marker[] {
  const typeById = new Map(types.map((type) => [type.id, type]));
  const chosen = new Set(selected);
  const result: Marker[] = [];
  for (const cue of cues) {
    const type = typeById.get(cue.typeId);
    if (!type) continue;
    const x = xAtSample(view, sampleAtFrame(cue.frame, sampleRate, rate));
    const fade = fadeFrames(cues, cue, rate);
    const fadeWidthPx =
      fade > 0 ? xAtSample(view, sampleAtFrame(cue.frame + fade, sampleRate, rate)) - x : 0;
    if (x > view.widthPx + MARKER_MARGIN_PX || x + fadeWidthPx < -MARKER_MARGIN_PX) continue;
    result.push({
      cue,
      x,
      fadeWidthPx,
      color: type.color,
      selected: chosen.has(cue.id),
      locked: type.locked,
    });
  }
  return result;
}

/** Rounded to the nearest frame, the same way in both directions. */
export function frameDelta(
  view: View,
  sampleRate: number,
  rate: FrameRate,
  fromX: number,
  toX: number,
): number {
  const [frames, seconds] = exactFps(rate);
  const exact = ((toX - fromX) * view.samplesPerPixel * frames) / (seconds * sampleRate);
  return Math.sign(exact) * Math.round(Math.abs(exact)) || 0;
}

export function rangeBetween(
  cues: readonly Cue[],
  anchorId: string | null,
  targetId: string,
): string[] {
  const anchor = cues.findIndex((cue) => cue.id === anchorId);
  const target = cues.findIndex((cue) => cue.id === targetId);
  if (anchor < 0 || target < 0) return [targetId];
  const [from, to] = anchor < target ? [anchor, target] : [target, anchor];
  return cues.slice(from, to + 1).map((cue) => cue.id);
}
