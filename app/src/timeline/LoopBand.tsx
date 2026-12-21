import { type PointerEvent as ReactPointerEvent, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { Track } from "../backend/port";
import { useShowMode } from "../show/showMode";
import { nearestFrameSample } from "../timecode/timecode";
import {
  fitLoop,
  loopFor,
  loopPlays,
  loopsLocked,
  setLoopPoint,
  useLoops,
} from "../transport/loop";
import { type Extent, sampleAtX, type View, xNearView } from "./geometry";
import { trackPointer } from "./hooks";
import "./loop.css";

/** The A–B loop of the track over the ruler, its two edges dragged to move A and B. */
export function LoopBand(props: { view: View; track: Track; sampleRate: number; extent: Extent }) {
  const { view, track, sampleRate, extent } = props;
  const { t } = useTranslation();
  const loop = useLoops((state) => state.byTrack[track.id]);
  const heard = useLoops((state) => (state.heard?.trackId === track.id ? state.heard : null));
  const showMode = useShowMode((state) => state.on);
  const chasing = useLoops((state) => state.chasing);
  const plays = useLoops((state) => loopPlays(state, track.id));
  const [dragging, setDragging] = useState(false);
  // A page turn, a zoom or another track during a drag: the move reads them as they are now.
  const latest = useRef({ view, track, sampleRate, extent });
  latest.current = { view, track, sampleRate, extent };
  // Ends a drag under way and writes nothing.
  const cancel = useRef<(() => void) | null>(null);
  useEffect(() => () => cancel.current?.(), []);
  if (!loop || (loop.a === null && loop.b === null && !loop.on)) return null;
  const fitted = fitLoop(loop, {
    sampleRate,
    frames: extent.lastSample,
    frameRate: track.frameRate,
  });
  // What the engine plays, once it does; what it would be asked while not, or while dragged.
  const span =
    plays && heard && !dragging ? { start: heard.startSeconds, end: heard.endSeconds } : fitted;
  if (!span) return null;
  const left = xNearView(view, span.start * sampleRate);
  const right = xNearView(view, span.end * sampleRate);
  if (right < 0 || left > view.widthPx) return null;
  const locked = showMode || chasing;

  const drag = (start: "a" | "b") => (event: ReactPointerEvent) => {
    if (event.button !== 0 || locked) return;
    event.preventDefault();
    cancel.current?.();
    // The ruler, not the band: the band moves with the view and may go out of it mid-drag.
    const ruler = event.currentTarget.parentElement?.parentElement;
    const box = ruler?.getBoundingClientRect().left ?? 0;
    const trackId = track.id;
    let which = start;
    const moveTo = (clientX: number) => {
      const { view, track, sampleRate, extent } = latest.current;
      if (track.id !== trackId) {
        cancel.current?.();
        return;
      }
      if (loopsLocked()) return;
      const sample = Math.min(Math.max(sampleAtX(view, clientX - box), 0), extent.lastSample);
      const seconds = nearestFrameSample(Math.round(sample), sampleRate, track.frameRate);
      const at = Math.min(Math.max(seconds, 0), extent.lastSample) / sampleRate;
      const now = loopFor(trackId);
      // Dragged past the other edge, this edge becomes the other point.
      if (which === "a" && now.b !== null && at > now.b) which = "b";
      else if (which === "b" && now.a !== null && at < now.a) which = "a";
      setLoopPoint(trackId, which, at);
    };
    setDragging(true);
    const stop = trackPointer(
      (moved) => moveTo(moved.clientX),
      () => {
        cancel.current = null;
        setDragging(false);
      },
    );
    cancel.current = () => {
      cancel.current = null;
      stop();
      setDragging(false);
    };
    moveTo(event.clientX);
  };

  return (
    <div
      className="timeline-loop"
      data-testid="timeline-loop"
      data-on={plays ? "true" : undefined}
      style={{ left: `${left}px`, width: `${Math.max(right - left, 1)}px` }}
    >
      {locked ? null : (
        <>
          <span
            className="timeline-loop-edge timeline-loop-a"
            data-testid="loop-edge-a"
            title={t("loop.dragA")}
            onPointerDown={drag("a")}
          />
          <span
            className="timeline-loop-edge timeline-loop-b"
            data-testid="loop-edge-b"
            title={t("loop.dragB")}
            onPointerDown={drag("b")}
          />
        </>
      )}
    </div>
  );
}
