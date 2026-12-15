import { type PointerEvent as ReactPointerEvent, useLayoutEffect, useMemo, useRef } from "react";
import {
  clampView,
  type Extent,
  fitAll,
  sampleAtX,
  type View,
  viewFromRange,
  xAtSample,
} from "./geometry";
import { trackPointer } from "./hooks";
import { paintWaveform, prepare, readTheme } from "./paint";
import { type PeakLevels, peakColumns } from "./peaks";

const HEIGHT = 32;

interface OverviewProps {
  levels: PeakLevels;
  extent: Extent;
  view: View;
  positionSamples: number;
  color: string;
  pixelRatio: number;
  onView(view: View): void;
}

type Grip = "move" | "start" | "end";

/** The whole track in a strip, with the visible part as a box to drag and stretch. */
export function Overview(props: OverviewProps) {
  const { levels, extent, view, positionSamples, color, pixelRatio, onView } = props;
  const canvas = useRef<HTMLCanvasElement>(null);
  const whole = useMemo(() => fitAll(extent, view.widthPx), [extent, view.widthPx]);
  const columns = useMemo(
    () => peakColumns(levels, whole, pixelRatio),
    [levels, whole, pixelRatio],
  );

  useLayoutEffect(() => {
    if (!canvas.current) return;
    const context = prepare(canvas.current, whole.widthPx, HEIGHT, pixelRatio);
    if (!context) return;
    paintWaveform(
      context,
      {
        width: whole.widthPx,
        height: HEIGHT,
        pixelRatio,
        columns,
        audioStartX: xAtSample(whole, 0),
        audioEndX: xAtSample(whole, extent.lastSample),
        color,
      },
      readTheme(canvas.current),
    );
  }, [whole, columns, extent, color, pixelRatio]);

  const drag = (grip: Grip) => (event: ReactPointerEvent) => {
    if (event.button !== 0) return;
    event.stopPropagation();
    const pressedAt = event.clientX;
    const start = view.startSample;
    const end = sampleAtX(view, view.widthPx);
    const narrowest = view.widthPx;
    trackPointer((moved) => {
      const delta = (moved.clientX - pressedAt) * whole.samplesPerPixel;
      if (grip === "move") onView(clampView({ ...view, startSample: start + delta }, extent));
      if (grip === "start") {
        const from = Math.min(Math.max(start + delta, extent.firstSample), end - narrowest);
        onView(viewFromRange(from, end, view.widthPx, extent));
      }
      if (grip === "end") {
        const to = Math.max(Math.min(end + delta, extent.lastSample), start + narrowest);
        onView(viewFromRange(start, to, view.widthPx, extent));
      }
    });
  };

  const centreOn = (event: ReactPointerEvent) => {
    if (event.button !== 0) return;
    const x = event.clientX - event.currentTarget.getBoundingClientRect().left;
    const half = (view.widthPx * view.samplesPerPixel) / 2;
    onView(clampView({ ...view, startSample: sampleAtX(whole, x) - half }, extent));
  };

  const left = xAtSample(whole, view.startSample);
  const width = (view.widthPx * view.samplesPerPixel) / whole.samplesPerPixel;
  return (
    <div className="overview" aria-hidden="true" onPointerDown={centreOn}>
      <canvas ref={canvas} />
      <div
        className="overview-playhead"
        style={{ transform: `translateX(${xAtSample(whole, positionSamples)}px)` }}
      />
      <div
        className="overview-box"
        data-testid="overview-box"
        style={{ left: `${left}px`, width: `${width}px` }}
        onPointerDown={drag("move")}
      >
        <div className="overview-grip overview-grip-start" onPointerDown={drag("start")} />
        <div className="overview-grip overview-grip-end" onPointerDown={drag("end")} />
      </div>
    </div>
  );
}
