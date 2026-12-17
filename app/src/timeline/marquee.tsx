import type { Cue, FrameRate } from "../backend/port";
import { useDocument } from "../document/store";
import { sampleAtFrame } from "../timecode/timecode";
import { type View, xAtSample } from "./geometry";
import "./marquee.css";

/** Less movement than this between press and release is a click, not a box. */
export const MARQUEE_THRESHOLD_PX = 4;

/** A box in the pixels of the area it is drawn in, edges in order. */
export interface Box {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

interface Point {
  clientX: number;
  clientY: number;
}

export interface MarqueeHandlers {
  /** The box as it is drawn, clamped to the area; null when it goes away. */
  onDraw(box: Box | null): void;
  /** Released before the pointer moved past the threshold. */
  onClick(): void;
  /** Released after drawing a box; `add` when Shift was held at the press or the release. */
  onDone(box: Box, add: boolean): void;
}

/**
 * Follows the pointer from a press in `area` until its release. Escape drops the box and
 * changes nothing; so does a cancelled pointer.
 */
export function trackMarquee(
  press: Point & { shiftKey: boolean },
  area: HTMLElement,
  handlers: MarqueeHandlers,
): void {
  let drawing = false;
  let last: Box | null = null;
  const boxTo = (point: Point): Box => {
    const rect = area.getBoundingClientRect();
    const clamp = (value: number, size: number) => Math.min(Math.max(value, 0), size);
    const x0 = clamp(press.clientX - rect.left, rect.width);
    const y0 = clamp(press.clientY - rect.top, rect.height);
    const x1 = clamp(point.clientX - rect.left, rect.width);
    const y1 = clamp(point.clientY - rect.top, rect.height);
    return {
      left: Math.min(x0, x1),
      right: Math.max(x0, x1),
      top: Math.min(y0, y1),
      bottom: Math.max(y0, y1),
    };
  };
  const stop = () => {
    window.removeEventListener("pointermove", onMove);
    window.removeEventListener("pointerup", onUp);
    window.removeEventListener("pointercancel", onCancel);
    window.removeEventListener("keydown", onKey, true);
  };
  const onMove = (event: PointerEvent) => {
    const far =
      Math.abs(event.clientX - press.clientX) >= MARQUEE_THRESHOLD_PX ||
      Math.abs(event.clientY - press.clientY) >= MARQUEE_THRESHOLD_PX;
    if (!drawing && !far) return;
    drawing = true;
    last = boxTo(event);
    handlers.onDraw(last);
  };
  const onUp = (event: PointerEvent) => {
    stop();
    if (!drawing) {
      handlers.onClick();
      return;
    }
    const box = boxTo(event);
    handlers.onDraw(null);
    handlers.onDone(box, press.shiftKey || event.shiftKey);
  };
  const onCancel = () => {
    stop();
    if (drawing) handlers.onDraw(null);
  };
  const onKey = (event: KeyboardEvent) => {
    if (event.key !== "Escape") return;
    // Escape belongs to the box while it is drawn, not to a dialog or an edit behind it.
    event.preventDefault();
    event.stopPropagation();
    stop();
    if (drawing || last) handlers.onDraw(null);
  };
  window.addEventListener("pointermove", onMove);
  window.addEventListener("pointerup", onUp);
  window.addEventListener("pointercancel", onCancel);
  window.addEventListener("keydown", onKey, true);
}

/** The cues whose pin lies between `left` and `right` in the pixels of `view`. */
export function cuesBetween(
  cues: readonly Cue[],
  view: View,
  sampleRate: number,
  rate: FrameRate,
  left: number,
  right: number,
): string[] {
  return cues
    .filter((cue) => {
      const x = xAtSample(view, sampleAtFrame(cue.frame, sampleRate, rate));
      return x >= left && x <= right;
    })
    .map((cue) => cue.id);
}

/** Selects `picked`, or adds it to the selection; the selection store as clicks use it. */
export function selectPicked(picked: readonly string[], add: boolean): void {
  const store = useDocument.getState();
  if (!add) {
    store.selectCues([...picked], picked[0] ?? null);
    return;
  }
  const had = new Set(store.selectedCueIds);
  const more = picked.filter((id) => !had.has(id));
  store.selectCues([...store.selectedCueIds, ...more], store.cueAnchorId ?? more[0] ?? null);
}

/** The faint box itself, placed in the area it was drawn in. */
export function Marquee({ box }: { box: Box }) {
  return (
    <div
      className="marquee"
      aria-hidden
      style={{
        left: `${box.left}px`,
        top: `${box.top}px`,
        width: `${box.right - box.left}px`,
        height: `${box.bottom - box.top}px`,
      }}
    />
  );
}
