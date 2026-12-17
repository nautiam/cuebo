import {
  type PointerEvent as ReactPointerEvent,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { useTranslation } from "react-i18next";
import {
  fileNameOf,
  isVideoFile,
  type MediaAnalysis,
  type Track,
  type VideoSlot,
} from "../backend/port";
import { useDocument } from "../document/store";
import { SlotNotice, SlotVolume, useAuxState } from "../panels/SlotMixControls";
import { useFileMedia } from "../project/mediaCache";
import { useSession } from "../project/session";
import { useShowMode } from "../show/showMode";
import { useMixPreview } from "../transport/engineTracks";
import { playablePath, useVideoSource, VIDEO_SLOTS } from "../video/sources";
import { type View, xAtSample } from "./geometry";
import { trackPointer } from "./hooks";
import { barSpan, draggedOffset, slotView, useLineUp } from "./lineUp";
import { paintWaveform, prepare, readTheme } from "./paint";
import { buildLevels, peakColumns } from "./peaks";
import { useVideoDuration } from "./videoDuration";

export interface LineUpLanesProps {
  view: View;
  track: Track;
  sampleRate: number;
  /** The end of the music, where a bar of unknown length stops. */
  lastSample: number;
  pixelRatio: number;
}

const LANE_HEIGHT = 24;

/** Less than this between press and move is not yet a drag. */
const DRAG_THRESHOLD_PX = 3;

/** A lane for Media 2 and 3 of the track, shown while Media Line-Up is on. */
export function LineUpLanes(props: LineUpLanesProps) {
  const { t } = useTranslation();
  const on = useLineUp((state) => state.on);
  if (!on) return null;
  const slots = VIDEO_SLOTS.filter((slot) => props.track.media[slot]);
  return (
    // biome-ignore lint/a11y/useSemanticElements: a fieldset would bring a legend and a frame
    <div
      className="lineup-lanes"
      data-testid="lineup-lanes"
      role="group"
      aria-label={t("lineUp.label")}
    >
      {slots.length === 0 ? <p className="lineup-empty">{t("lineUp.noMedia")}</p> : null}
      {slots.map((slot) => (
        // A drag belongs to one track: another track's lane is another lane.
        <Lane key={`${props.track.id}:${slot}`} slot={slot} {...props} />
      ))}
    </div>
  );
}

function Lane({
  slot,
  view,
  track,
  sampleRate,
  lastSample,
  pixelRatio,
}: LineUpLanesProps & { slot: VideoSlot }) {
  const { t } = useTranslation();
  const media = track.media[slot];
  const path = media?.absolutePath ?? null;
  const source = useVideoSource(track.id, slot);
  const videoDuration = useVideoDuration(path, source?.status === "ready" ? source.url : null);
  const playable = useSession((state) => playablePath(track, slot, state.unverifiedPaths));
  const sound = useFileMedia(playable);
  const analysis = sound.status === "ready" ? sound.analysis : null;
  const duration = videoDuration ?? (analysis ? analysis.frames / analysis.sampleRate : null);
  const locked = useShowMode((state) => state.on);
  // The offset shown while a drag is on; the document changes once, on release.
  const [dragging, setDragging] = useState<number | null>(null);
  const latest = useRef({ view, sampleRate, rate: track.frameRate });
  latest.current = { view, sampleRate, rate: track.frameRate };
  // Ends a drag under way and writes nothing.
  const cancel = useRef<(() => void) | null>(null);
  useEffect(() => () => cancel.current?.(), []);
  useEffect(() => {
    if (locked) cancel.current?.();
  }, [locked]);
  if (!media || !path) return null;
  const seconds = dragging ?? media.offsetSeconds;
  const span = barSpan(view, sampleRate, seconds, duration, lastSample);
  const n = slot === "aux1" ? 2 : 3;

  const press = (event: ReactPointerEvent) => {
    if (event.button !== 0 || locked) return;
    // The lanes sit apart from the waveform, but nothing under them should take this press.
    event.preventDefault();
    event.stopPropagation();
    cancel.current?.();
    const start = media.offsetSeconds;
    const fromX = event.clientX;
    const trackId = track.id;
    // The scale of the press: a zoom during the drag must not move the bar off the pointer.
    const samplesPerPixel = latest.current.view.samplesPerPixel;
    let moved = start;
    // An offset off the frame grid is left alone until the pointer really moves.
    let started = false;
    const stopKeys = () => window.removeEventListener("keydown", onKey, true);
    const onKey = (key: KeyboardEvent) => {
      if (key.key !== "Escape") return;
      key.preventDefault();
      key.stopPropagation();
      cancel.current?.();
    };
    window.addEventListener("keydown", onKey, true);
    setDragging(start);
    const stopPointer = trackPointer(
      (move) => {
        const dx = move.clientX - fromX;
        if (!started && Math.abs(dx) < DRAG_THRESHOLD_PX) return;
        started = true;
        const { sampleRate, rate } = latest.current;
        moved = draggedOffset(start, dx, samplesPerPixel, sampleRate, rate, move.shiftKey);
        setDragging(moved);
      },
      (end) => {
        stopKeys();
        cancel.current = null;
        setDragging(null);
        if (end.type === "pointercancel" || !started || moved === start) return;
        if (useShowMode.getState().on) return;
        useDocument.getState().setVideoOffset(trackId, slot, moved);
      },
    );
    cancel.current = () => {
      cancel.current = null;
      stopPointer();
      stopKeys();
      setDragging(null);
    };
  };

  const name = fileNameOf(path);
  return (
    <div
      className="lineup-lane"
      data-testid={`lineup-lane-${slot}`}
      data-hidden={media.hidden && isVideoFile(path) ? "true" : undefined}
    >
      {analysis ? (
        <SlotWave
          slot={slot}
          analysis={analysis}
          view={view}
          sampleRate={sampleRate}
          offsetSeconds={seconds}
          pixelRatio={pixelRatio}
          color={track.color}
        />
      ) : null}
      <button
        type="button"
        tabIndex={-1}
        className="lineup-bar"
        data-testid={`lineup-bar-${slot}`}
        data-unknown={duration === null ? "true" : undefined}
        data-audio={analysis ? "true" : undefined}
        data-locked={locked ? "true" : undefined}
        data-dragging={dragging === null ? undefined : "true"}
        aria-label={t("lineUp.bar", { n, name, seconds: seconds.toFixed(3) })}
        style={{ left: `${span.left}px`, width: `${span.width}px` }}
        onPointerDown={press}
      >
        <span className="lineup-name">
          {t("video.slot", { n })}: {name}
        </span>
      </button>
      <LaneMix track={track} slot={slot} locked={locked} />
    </div>
  );
}

function SlotWave(props: {
  slot: VideoSlot;
  analysis: MediaAnalysis;
  view: View;
  sampleRate: number;
  offsetSeconds: number;
  pixelRatio: number;
  color: string;
}) {
  const { slot, analysis, view, sampleRate, offsetSeconds, pixelRatio, color } = props;
  const canvas = useRef<HTMLCanvasElement>(null);
  const levels = useMemo(() => buildLevels(analysis), [analysis]);
  const columns = useMemo(
    () =>
      peakColumns(
        levels,
        slotView(view, sampleRate, offsetSeconds, analysis.sampleRate),
        pixelRatio,
      ),
    [levels, view, sampleRate, offsetSeconds, analysis.sampleRate, pixelRatio],
  );
  useLayoutEffect(() => {
    if (!canvas.current) return;
    const context = prepare(canvas.current, view.widthPx, LANE_HEIGHT, pixelRatio);
    if (!context) return;
    const start = offsetSeconds * sampleRate;
    const length = (analysis.frames / analysis.sampleRate) * sampleRate;
    paintWaveform(
      context,
      {
        width: view.widthPx,
        height: LANE_HEIGHT,
        pixelRatio,
        columns,
        audioStartX: xAtSample(view, start),
        audioEndX: xAtSample(view, start + length),
        color,
      },
      readTheme(canvas.current),
    );
  }, [view, columns, pixelRatio, offsetSeconds, sampleRate, analysis, color]);
  return (
    <canvas
      ref={canvas}
      className="lineup-wave"
      data-testid={`lineup-wave-${slot}`}
      style={{ width: `${view.widthPx}px`, height: `${LANE_HEIGHT}px` }}
    />
  );
}

function takePreview(trackId: string, slot: VideoSlot) {
  const { preview } = useMixPreview.getState();
  if (preview?.trackId !== trackId || preview.slot !== slot) return null;
  useMixPreview.setState({ preview: null });
  return preview;
}

/** The slot's volume and mute. A drag is heard as it goes and written once, on release. */
function LaneMix({ track, slot, locked }: { track: Track; slot: VideoSlot; locked: boolean }) {
  const { t } = useTranslation();
  const n = slot === "aux1" ? 2 : 3;
  const trackId = track.id;
  const media = track.media[slot];
  const previewed = useMixPreview((state) =>
    state.preview?.trackId === trackId && state.preview.slot === slot ? state.preview.gainDb : null,
  );
  const aux = useAuxState(trackId, slot);
  // A drag cut short by Show Mode or by the lane going away writes nothing.
  useEffect(() => {
    if (locked) takePreview(trackId, slot);
  }, [locked, trackId, slot]);
  useEffect(() => () => void takePreview(trackId, slot), [trackId, slot]);
  if (!media) return null;
  const commit = () => {
    const preview = takePreview(trackId, slot);
    if (!preview || useShowMode.getState().on) return;
    useDocument.getState().setSlotGain(trackId, slot, preview.gainDb);
  };
  return (
    <div className="lineup-mix">
      <SlotNotice state={aux} />
      <SlotVolume
        label={t("video.volumeOf", { n })}
        value={previewed ?? media.gainDb}
        disabled={locked}
        onInput={(gainDb) => useMixPreview.setState({ preview: { trackId, slot, gainDb } })}
        onCommit={commit}
      />
      <button
        type="button"
        className="lineup-mute"
        aria-label={t("video.muteOf", { n })}
        aria-pressed={media.muted}
        disabled={locked}
        onClick={() => useDocument.getState().setSlotMuted(trackId, slot, !media.muted)}
      >
        {t("video.muteShort")}
      </button>
    </div>
  );
}
