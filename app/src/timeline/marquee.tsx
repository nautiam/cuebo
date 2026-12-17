import {
  type PointerEvent as ReactPointerEvent,
  type RefObject,
  useEffect,
  useLayoutEffect,
  useRef,
} from "react";
import type { Cue, FrameRate } from "../backend/port";
import { useDocument } from "../document/store";
import { sampleAtFrame } from "../timecode/timecode";
import { sampleAtX, type View, xAtSample } from "./geometry";
import "./marquee.css";

/** Less movement than this between press and release is a click, not a box. */
export const MARQUEE_THRESHOLD_PX = 4;

interface Point {
  clientX: number;
  clientY: number;
}

interface Press extends Point {
  shiftKey: boolean;
  pointerId?: number;
  /** Takes the pointer, so that its release outside the window still arrives. */
  target?: EventTarget | null;
}

export interface TrackHandlers {
  /** The pointer moved, once it is past the threshold. */
  onMove(point: Point): void;
  /** Released before the pointer moved past the threshold. */
  onClick(): void;
  /** Released after drawing a box; `add` when Shift was held at the press or the release. */
  onDone(point: Point, add: boolean): void;
  /** The box went away without a selection: Escape, a cancelled pointer, the window left. */
  onCancel(): void;
}

/**
 * Follows the pointer that pressed until its release; returns what stops it early. Escape drops
 * a drawn box; before the threshold it is left to the rest of the app.
 */
export function trackMarquee(press: Press, handlers: TrackHandlers): () => void {
  let drawing = false;
  const captured =
    press.target instanceof Element && typeof press.target.setPointerCapture === "function"
      ? press.target
      : null;
  const ours = (event: PointerEvent) =>
    press.pointerId === undefined || event.pointerId === press.pointerId;
  const stop = () => {
    window.removeEventListener("pointermove", onMove);
    window.removeEventListener("pointerup", onUp);
    window.removeEventListener("pointercancel", onCancel);
    window.removeEventListener("keydown", onKey, true);
    window.removeEventListener("blur", cancel);
    captured?.removeEventListener("lostpointercapture", onLost);
  };
  function cancel() {
    stop();
    if (drawing) handlers.onCancel();
  }
  const onMove = (event: PointerEvent) => {
    if (!ours(event)) return;
    const far =
      Math.abs(event.clientX - press.clientX) >= MARQUEE_THRESHOLD_PX ||
      Math.abs(event.clientY - press.clientY) >= MARQUEE_THRESHOLD_PX;
    if (!drawing && !far) return;
    drawing = true;
    handlers.onMove(event);
  };
  const onUp = (event: PointerEvent) => {
    if (!ours(event)) return;
    stop();
    if (drawing) handlers.onDone(event, press.shiftKey || event.shiftKey);
    else handlers.onClick();
  };
  const onCancel = (event: PointerEvent) => {
    if (ours(event)) cancel();
  };
  // The capture is let go after the release has been handled; earlier, something took it.
  const onLost = (event: Event) => {
    if (ours(event as PointerEvent)) cancel();
  };
  const onKey = (event: KeyboardEvent) => {
    if (event.key !== "Escape" || !drawing) return;
    // Escape belongs to the box while it is drawn, not to a dialog or an edit behind it.
    event.preventDefault();
    event.stopPropagation();
    cancel();
  };
  window.addEventListener("pointermove", onMove);
  window.addEventListener("pointerup", onUp);
  window.addEventListener("pointercancel", onCancel);
  window.addEventListener("keydown", onKey, true);
  window.addEventListener("blur", cancel);
  if (captured && press.pointerId !== undefined) {
    try {
      captured.setPointerCapture(press.pointerId);
      captured.addEventListener("lostpointercapture", onLost);
    } catch {
      // A pointer that is already gone cannot be taken; its release still reaches the window.
    }
  }
  return cancel;
}

/** A box in samples across and in pixels of the area down, as it was drawn. */
export interface Sweep {
  fromSample: number;
  toSample: number;
  top: number;
  bottom: number;
}

export interface MarqueeOptions {
  /** Where the box is drawn and the pointer is measured. */
  area: RefObject<HTMLElement | null>;
  /** The view now: the box is redrawn when it changes. */
  view: View | null;
  /** What the drag belongs to (a track); another one at the release drops the box. */
  owner(): string | null;
  onClick(press: Press): void;
  onDone(sweep: Sweep, add: boolean): void;
}

interface Drag {
  owner: string | null;
  pressSample: number;
  pressY: number;
  x: number;
  y: number;
  drawn: boolean;
}

const clamp = (value: number, size: number) => Math.min(Math.max(value, 0), size);

/**
 * Box selection over `area`. The press is kept as a sample, so a view that scrolls or zooms
 * during the drag keeps the time it started at. The box is written straight to its element:
 * drawing it renders nothing.
 */
export function useMarquee(options: MarqueeOptions) {
  const latest = useRef(options);
  latest.current = options;
  const box = useRef<HTMLDivElement>(null);
  const drag = useRef<Drag | null>(null);
  const cancel = useRef<(() => void) | null>(null);

  const draw = () => {
    const element = box.current;
    const now = drag.current;
    const { view } = latest.current;
    if (!element) return;
    if (!now?.drawn || !view) {
      element.hidden = true;
      return;
    }
    const start = clamp(xAtSample(view, now.pressSample), view.widthPx);
    const left = Math.min(start, now.x);
    const top = Math.min(now.pressY, now.y);
    element.hidden = false;
    element.style.left = `${left}px`;
    element.style.top = `${top}px`;
    element.style.width = `${Math.max(start, now.x) - left}px`;
    element.style.height = `${Math.max(now.pressY, now.y) - top}px`;
  };
  const drawRef = useRef(draw);
  drawRef.current = draw;

  // biome-ignore lint/correctness/useExhaustiveDependencies: the box follows a view that moves
  useLayoutEffect(() => drawRef.current(), [options.view]);
  useEffect(() => () => cancel.current?.(), []);

  const press = (event: ReactPointerEvent) => {
    const area = latest.current.area.current;
    const view = latest.current.view;
    if (event.button !== 0 || !area || !view) return;
    cancel.current?.();
    const rect = area.getBoundingClientRect();
    const at = (point: Point) => ({
      x: clamp(point.clientX - rect.left, Math.min(rect.width, view.widthPx)),
      y: clamp(point.clientY - rect.top, rect.height),
    });
    const start = at(event);
    drag.current = {
      owner: latest.current.owner(),
      pressSample: sampleAtX(view, start.x),
      pressY: start.y,
      ...start,
      drawn: false,
    };
    const end = () => {
      drag.current = null;
      cancel.current = null;
      drawRef.current();
    };
    const pressed: Press = {
      clientX: event.clientX,
      clientY: event.clientY,
      shiftKey: event.shiftKey,
      pointerId: event.pointerId,
      target: event.currentTarget,
    };
    cancel.current = trackMarquee(pressed, {
      onMove: (point) => {
        const now = drag.current;
        if (!now) return;
        Object.assign(now, at(point), { drawn: true });
        drawRef.current();
      },
      onClick: () => {
        end();
        latest.current.onClick(pressed);
      },
      onDone: (point, add) => {
        const now = drag.current;
        end();
        const { view: shown, owner, onDone } = latest.current;
        if (!now || !shown || now.owner !== owner()) return;
        const { x, y } = at(point);
        const sample = sampleAtX(shown, x);
        onDone(
          {
            fromSample: Math.min(now.pressSample, sample),
            toSample: Math.max(now.pressSample, sample),
            top: Math.min(now.pressY, y),
            bottom: Math.max(now.pressY, y),
          },
          add,
        );
      },
      onCancel: end,
    });
  };

  const element = <div ref={box} className="marquee" aria-hidden hidden />;
  return { press, element };
}

/** The cues whose pin lies from `fromSample` to `toSample`. */
export function cuesBetween(
  cues: readonly Cue[],
  sampleRate: number,
  rate: FrameRate,
  fromSample: number,
  toSample: number,
): string[] {
  return cues
    .filter((cue) => {
      const sample = sampleAtFrame(cue.frame, sampleRate, rate);
      return sample >= fromSample && sample <= toSample;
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
