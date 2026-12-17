import { type PointerEvent as ReactPointerEvent, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { fileNameOf, type Track, type VideoSlot } from "../backend/port";
import { useDocument } from "../document/store";
import { useShowMode } from "../show/showMode";
import { useVideoSource, VIDEO_SLOTS } from "../video/sources";
import type { View } from "./geometry";
import { trackPointer } from "./hooks";
import { barSpan, draggedOffset, useLineUp } from "./lineUp";
import { useVideoDuration } from "./videoDuration";

export interface LineUpLanesProps {
  view: View;
  track: Track;
  sampleRate: number;
  /** The end of the music, where a bar of unknown length stops. */
  lastSample: number;
}

/** A lane for each video slot of the track, shown while Media Line-Up is on. */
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
      {slots.length === 0 ? <p className="lineup-empty">{t("lineUp.noVideo")}</p> : null}
      {slots.map((slot) => (
        <Lane key={slot} slot={slot} {...props} />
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
}: LineUpLanesProps & { slot: VideoSlot }) {
  const { t } = useTranslation();
  const media = track.media[slot];
  const path = media?.absolutePath ?? null;
  const source = useVideoSource(track.id, slot);
  const duration = useVideoDuration(path, source?.status === "ready" ? source.url : null);
  const locked = useShowMode((state) => state.on);
  // The offset shown while a drag is on; the document changes once, on release.
  const [dragging, setDragging] = useState<number | null>(null);
  const latest = useRef({ view, sampleRate, rate: track.frameRate });
  latest.current = { view, sampleRate, rate: track.frameRate };
  if (!media || !path) return null;
  const seconds = dragging ?? media.offsetSeconds;
  const span = barSpan(view, sampleRate, seconds, duration, lastSample);
  const n = slot === "aux1" ? 1 : 2;

  const press = (event: ReactPointerEvent) => {
    if (event.button !== 0 || locked) return;
    // The lanes sit apart from the waveform, but nothing under them should take this press.
    event.preventDefault();
    event.stopPropagation();
    const start = media.offsetSeconds;
    const fromX = event.clientX;
    let moved = start;
    let cancelled = false;
    const stopKeys = () => window.removeEventListener("keydown", onKey, true);
    const onKey = (key: KeyboardEvent) => {
      if (key.key !== "Escape") return;
      key.preventDefault();
      key.stopPropagation();
      cancelled = true;
      stopKeys();
      setDragging(null);
    };
    window.addEventListener("keydown", onKey, true);
    setDragging(start);
    trackPointer(
      (move) => {
        if (cancelled) return;
        const { view, sampleRate, rate } = latest.current;
        const dx = move.clientX - fromX;
        moved = draggedOffset(start, dx, view.samplesPerPixel, sampleRate, rate, move.shiftKey);
        setDragging(moved);
      },
      (end) => {
        stopKeys();
        setDragging(null);
        if (cancelled || end.type === "pointercancel" || moved === start) return;
        useDocument.getState().setVideoOffset(track.id, slot, moved);
      },
    );
  };

  const name = fileNameOf(path);
  return (
    <div
      className="lineup-lane"
      data-testid={`lineup-lane-${slot}`}
      data-hidden={media.hidden ? "true" : undefined}
    >
      <button
        type="button"
        tabIndex={-1}
        className="lineup-bar"
        data-testid={`lineup-bar-${slot}`}
        data-unknown={duration === null ? "true" : undefined}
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
    </div>
  );
}
