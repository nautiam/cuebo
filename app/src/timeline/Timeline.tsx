import {
  type PointerEvent as ReactPointerEvent,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { useTranslation } from "react-i18next";
import type { MediaAnalysis, Track } from "../backend/port";
import { useCueSession } from "../cues/session";
import { trackCues } from "../document/cueQueries";
import { useDocument } from "../document/store";
import { useUi } from "../panels/ui";
import { type MediaState, useTrackMedia } from "../project/mediaCache";
import { useShowMode } from "../show/showMode";
import { incomingSample } from "../timecode/incoming";
import { frameAtSample, nearestFrameSample } from "../timecode/timecode";
import { useEngineStatus } from "../transport/engineStatus";
import { CueLayer, type CuePins, pinEvents } from "./CueLayer";
import { DrawGuard } from "./DrawGuard";
import {
  clampView,
  type Extent,
  fitAll,
  follow,
  isVisible,
  sampleAtX,
  scrollBy,
  type View,
  xAtSample,
  zoomAt,
} from "./geometry";
import { trackPointer, useCanvasFont, useElementSize, usePixelRatio } from "./hooks";
import { LineUpLanes } from "./LineUpLanes";
import { LoopBand } from "./LoopBand";
import { cuesBetween, selectPicked, useMarquee } from "./marquee";
import { Overview } from "./Overview";
import { paintRuler, paintWaveform, prepare, readTheme } from "./paint";
import { buildLevels, peakColumns } from "./peaks";
import { rulerTicks } from "./ruler";
import { sampleLine, useSampleWindow, windowColumns } from "./sampleWindows";
import "./timeline.css";
import { useTimelineView } from "./viewStore";

const RULER_HEIGHT = 24;
const WHEEL_ZOOM = 0.002;
// A pinch arrives as Ctrl + wheel with small deltas.
const PINCH_ZOOM = 0.01;
const LINE_PX = 16;

export interface TimelineProps {
  positionSamples: number;
  onSeek(sample: number): void;
  onEditCue?(cueId: string): void;
  playing?: boolean;
}

export function Timeline(props: TimelineProps) {
  const { t } = useTranslation();
  const track = useDocument((state) =>
    state.document.tracks.find((candidate) => candidate.id === state.selectedTrackId),
  );
  const media = useTrackMedia(track?.id ?? null);
  if (!track) return <div className="center-hint">{t("timeline.empty")}</div>;
  if (media.status !== "ready") return <MediaNotice track={track} media={media} />;
  return (
    <DrawGuard
      key={track.id}
      drawn={media.analysis}
      fallback={<div className="center-hint">{t("timeline.notDrawn")}</div>}
    >
      <Waveform track={track} analysis={media.analysis} {...props} />
    </DrawGuard>
  );
}

function MediaNotice({ track, media }: { track: Track; media: MediaState }) {
  const { t } = useTranslation();
  const locked = useShowMode((state) => state.on);
  if (media.status === "missing") {
    return (
      <div className="center-hint timeline-notice">
        <p>{t("details.missing")}</p>
        <button
          type="button"
          className="button"
          disabled={locked}
          onClick={() => useUi.setState({ relinkTrackId: track.id })}
        >
          {t("relink.locate")}
        </button>
      </div>
    );
  }
  const text =
    media.status === "loading"
      ? t("details.reading")
      : media.status === "error"
        ? t(`errors.${media.error.code}`)
        : t("details.noFile");
  return <div className="center-hint">{text}</div>;
}

interface WaveformProps extends TimelineProps {
  track: Track;
  analysis: MediaAnalysis;
}

const noEdit = () => {};

function Waveform(props: WaveformProps) {
  const { track, analysis, positionSamples, onSeek, onEditCue = noEdit, playing = false } = props;
  const main = useRef<HTMLDivElement>(null);
  const ruler = useRef<HTMLCanvasElement>(null);
  const wave = useRef<HTMLCanvasElement>(null);
  const size = useElementSize(main);
  const pixelRatio = usePixelRatio();
  const { sampleRate } = analysis;

  const levels = useMemo(() => buildLevels(analysis), [analysis]);
  const extent = useMemo<Extent>(
    () => ({
      firstSample: -Math.round(track.preRollSeconds * sampleRate),
      lastSample: analysis.frames,
    }),
    [track.preRollSeconds, sampleRate, analysis.frames],
  );

  // null shows the whole track, whatever the width becomes.
  const [zoom, setZoom] = useState<Pick<View, "startSample" | "samplesPerPixel"> | null>(null);
  const view = useMemo(() => {
    if (size.width <= 0) return null;
    return zoom ? clampView({ ...zoom, widthPx: size.width }, extent) : fitAll(extent, size.width);
  }, [zoom, size.width, extent]);

  useEffect(() => {
    useTimelineView.setState({ view, sampleRate });
  }, [view, sampleRate]);
  useEffect(() => () => useTimelineView.setState({ view: null }), []);

  const following = useRef(true);
  const wasPlaying = useRef(playing);
  const latest = useRef({ view, extent, width: size.width });
  latest.current = { view, extent, width: size.width };

  // Works from the pending view, so that wheel events arriving within one frame add up.
  const change = (update: (view: View) => View, byHand: boolean) => {
    if (byHand) following.current = false;
    setZoom((old) => {
      const { extent, width } = latest.current;
      if (width <= 0) return old;
      const whole = fitAll(extent, width);
      const current = old ? clampView({ ...old, widthPx: width }, extent) : whole;
      const next = update(current);
      if (next === current) return old;
      return next.samplesPerPixel >= whole.samplesPerPixel ? null : next;
    });
  };
  const changeRef = useRef(change);
  changeRef.current = change;

  // The pin layer gets handlers that keep their identity, so the playhead does not redraw it.
  const handlers = useRef({ onSeek, onEditCue, positionSamples });
  handlers.current = { onSeek, onEditCue, positionSamples };
  const seekFromLayer = useCallback((sample: number) => handlers.current.onSeek(sample), []);
  const editFromLayer = useCallback((cueId: string) => handlers.current.onEditCue(cueId), []);
  const playhead = useCallback(() => handlers.current.positionSamples, []);

  useEffect(() => {
    const current = latest.current;
    if (!current.view) return;
    const started = playing && !wasPlaying.current;
    wasPlaying.current = playing;
    // Looking elsewhere while it plays is respected until the playhead comes back into view.
    if (started || !playing || isVisible(current.view, positionSamples)) following.current = true;
    if (!following.current) return;
    changeRef.current((shown) => follow(shown, positionSamples, latest.current.extent), false);
  }, [positionSamples, playing]);

  useEffect(() => {
    const element = main.current;
    if (!element) return;
    const onWheel = (event: WheelEvent) => {
      event.preventDefault();
      const unit = event.deltaMode === 1 ? LINE_PX : 1;
      if (event.altKey || event.ctrlKey) {
        const x = event.clientX - element.getBoundingClientRect().left;
        const speed = event.ctrlKey ? PINCH_ZOOM : WHEEL_ZOOM;
        const factor = Math.exp(-event.deltaY * unit * speed);
        changeRef.current((shown) => zoomAt(shown, factor, x, latest.current.extent), true);
      } else {
        const delta = Math.abs(event.deltaX) > Math.abs(event.deltaY) ? event.deltaX : event.deltaY;
        changeRef.current((shown) => scrollBy(shown, delta * unit, latest.current.extent), true);
      }
    };
    // React listens passively, which cannot stop the page from zooming on a pinch.
    element.addEventListener("wheel", onWheel, { passive: false });
    return () => element.removeEventListener("wheel", onWheel);
  }, []);

  const ticks = useMemo(
    () => (view ? rulerTicks(view, sampleRate, track.frameRate, track.offsetFrames) : []),
    [view, sampleRate, track.frameRate, track.offsetFrames],
  );
  const samples = useSampleWindow(
    track.media.main?.absolutePath ?? null,
    track.ltcChannels,
    analysis,
    view,
    pixelRatio,
  );
  const line = useMemo(
    () =>
      view && samples && view.samplesPerPixel <= pixelRatio
        ? sampleLine(samples, view, analysis.frames)
        : null,
    [view, samples, pixelRatio, analysis.frames],
  );
  const columns = useMemo(() => {
    if (!view) return null;
    if (samples) return windowColumns(samples, view, pixelRatio, analysis.frames);
    return peakColumns(levels, view, pixelRatio);
  }, [levels, view, pixelRatio, samples, analysis.frames]);
  const maxFrame = frameAtSample(Math.max(0, analysis.frames - 1), sampleRate, track.frameRate);
  const canvasFont = useCanvasFont();
  const waveHeight = Math.max(size.height - RULER_HEIGHT, 0);

  useLayoutEffect(() => {
    if (!view || !ruler.current) return;
    const context = prepare(ruler.current, view.widthPx, RULER_HEIGHT, pixelRatio);
    const theme = { ...readTheme(ruler.current), font: canvasFont.font };
    if (context) paintRuler(context, RULER_HEIGHT, ticks, theme);
  }, [view, ticks, pixelRatio, canvasFont]);

  useLayoutEffect(() => {
    if (!view || !columns || !wave.current) return;
    const context = prepare(wave.current, view.widthPx, waveHeight, pixelRatio);
    if (!context) return;
    paintWaveform(
      context,
      {
        width: view.widthPx,
        height: waveHeight,
        pixelRatio,
        columns,
        audioStartX: xAtSample(view, 0),
        audioEndX: xAtSample(view, extent.lastSample),
        color: track.color,
        line,
      },
      readTheme(wave.current),
    );
  }, [view, columns, line, waveHeight, pixelRatio, extent, track.color]);

  const seekAt = (clientX: number, left: number) => {
    const current = latest.current;
    if (!current.view) return;
    const x = Math.min(Math.max(clientX - left, 0), current.view.widthPx);
    const { firstSample, lastSample } = current.extent;
    const sample = Math.min(Math.max(sampleAtX(current.view, x), firstSample), lastSample);
    const snapped = nearestFrameSample(Math.round(sample), sampleRate, track.frameRate);
    onSeek(Math.min(Math.max(snapped, firstSample), lastSample));
  };

  // The ruler scrubs: the playhead follows the pointer while it is held.
  const scrub = (event: ReactPointerEvent) => {
    if (event.button !== 0) return;
    const left = event.currentTarget.getBoundingClientRect().left;
    seekAt(event.clientX, left);
    trackPointer((moved) => seekAt(moved.clientX, left));
  };

  // The waveform draws a box to select cues; a press that hardly moves is a click. A press on a
  // pin is the pin's: the pins are drawn over the waveform but take no events of their own.
  const pins = useRef<CuePins>(null);
  const waveArea = useRef<HTMLDivElement>(null);
  const marquee = useMarquee({
    area: waveArea,
    view,
    owner: () => useDocument.getState().selectedTrackId,
    onClick: (press) => {
      // Shift keeps the selection, as it would be kept for a box.
      if (!press.shiftKey) useDocument.getState().selectCues([]);
      seekAt(press.clientX, waveArea.current?.getBoundingClientRect().left ?? 0);
    },
    onDone: (sweep, add) => {
      const { document, selectedTrackId } = useDocument.getState();
      const shown = document.tracks.find((one) => one.id === selectedTrackId);
      if (!shown) return;
      const cues = trackCues(document, shown.id, useCueSession.getState().solo);
      selectPicked(
        cuesBetween(cues, sampleRate, shown.frameRate, sweep.fromSample, sweep.toSample),
        add,
      );
    },
  });

  const playheadX = view ? xAtSample(view, positionSamples) : -1;
  // The second needle: where the timecode coming in puts this track, when it is inside it.
  const incoming = useEngineStatus((state) => state.status?.timecodeIn ?? null);
  const incomingAt = incoming ? incomingSample(incoming, track, sampleRate) : null;
  const inside =
    incomingAt !== null && incomingAt >= extent.firstSample && incomingAt <= extent.lastSample;
  const incomingX = view && inside ? xAtSample(view, incomingAt) : -1;
  return (
    <div className="timeline">
      <div className="timeline-main" ref={main}>
        <div className="timeline-ruler">
          <canvas
            ref={ruler}
            data-testid="timeline-ruler"
            onPointerDown={scrub}
            onDoubleClick={() => setZoom(null)}
          />
          {view ? (
            <LoopBand view={view} track={track} sampleRate={sampleRate} extent={extent} />
          ) : null}
        </div>
        <div className="timeline-wave" ref={waveArea}>
          <canvas ref={wave} data-testid="timeline-wave" {...pinEvents(pins, marquee.press)} />
          {view ? (
            <CueLayer
              view={view}
              track={track}
              sampleRate={sampleRate}
              maxFrame={maxFrame}
              height={waveHeight}
              pixelRatio={pixelRatio}
              pins={pins}
              playhead={playhead}
              onSeek={seekFromLayer}
              onEdit={editFromLayer}
            />
          ) : null}
          {marquee.element}
        </div>
        {view && playheadX >= 0 && playheadX <= view.widthPx ? (
          <div className="timeline-playhead" style={{ transform: `translateX(${playheadX}px)` }} />
        ) : null}
        {view && incomingX >= 0 && incomingX <= view.widthPx ? (
          <div
            className="timeline-playhead timeline-in-needle"
            data-testid="timeline-in-needle"
            style={{ transform: `translateX(${incomingX}px)` }}
          />
        ) : null}
      </div>
      {view ? (
        <LineUpLanes
          view={view}
          track={track}
          sampleRate={sampleRate}
          lastSample={extent.lastSample}
          pixelRatio={pixelRatio}
        />
      ) : null}
      {view ? (
        <Overview
          levels={levels}
          extent={extent}
          view={view}
          positionSamples={positionSamples}
          color={track.color}
          pixelRatio={pixelRatio}
          onView={(next) => change(() => next, true)}
        />
      ) : null}
    </div>
  );
}
