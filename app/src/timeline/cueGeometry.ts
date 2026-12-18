import type { Cue, CueType, FrameRate } from "../backend/port";
import { fadeFramesBefore } from "../document/cueQueries";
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

/** For each cue in time order, the frame of the next cue of its type at a later frame. */
function nextFrames(cues: readonly Cue[]): (number | undefined)[] {
  const result = new Array<number | undefined>(cues.length);
  // Per type: the earliest frame seen so far from the end, and the frame after that one.
  const ahead = new Map<string, { frame: number; after: number | undefined }>();
  for (let index = cues.length - 1; index >= 0; index--) {
    const cue = cues[index];
    if (!cue) continue;
    const seen = ahead.get(cue.typeId);
    if (!seen) {
      ahead.set(cue.typeId, { frame: cue.frame, after: undefined });
    } else if (seen.frame > cue.frame) {
      result[index] = seen.frame;
      ahead.set(cue.typeId, { frame: cue.frame, after: seen.frame });
    } else {
      result[index] = seen.after;
    }
  }
  return result;
}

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
  const following = nextFrames(cues);
  const result: Marker[] = [];
  for (const [index, cue] of cues.entries()) {
    const type = typeById.get(cue.typeId);
    if (!type) continue;
    const x = xAtSample(view, sampleAtFrame(cue.frame, sampleRate, rate));
    const fade = fadeFramesBefore(cue, rate, following[index]);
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

/** How far a pin's strip reaches before and after its frame's x. */
export const PIN_REACH_BEFORE_PX = 5;
export const PIN_REACH_AFTER_PX = 6;

/** Where a pin's line is drawn: its x snapped to the device pixel grid. */
export function drawnX(x: number, pixelRatio: number): number {
  return Math.round(x * pixelRatio) / pixelRatio;
}

/** `pins` in x order, as `markers` gives them; the hit is the one drawn on top. */
export function pinAt(pins: readonly Marker[], x: number, pixelRatio: number): Marker | null {
  let low = 0;
  let high = pins.length;
  while (low < high) {
    const middle = (low + high) >> 1;
    if (drawnX((pins[middle] as Marker).x, pixelRatio) + PIN_REACH_AFTER_PX > x) high = middle;
    else low = middle + 1;
  }
  let top: Marker | null = null;
  for (let index = low; index < pins.length; index++) {
    const pin = pins[index] as Marker;
    if (drawnX(pin.x, pixelRatio) - PIN_REACH_BEFORE_PX > x) break;
    if (pin.selected || !top?.selected) top = pin;
  }
  return top;
}
