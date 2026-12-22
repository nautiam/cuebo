import type { CSSProperties, KeyboardEvent, PointerEvent } from "react";
import { useTranslation } from "react-i18next";
import { useDocument } from "../document/store";
import { updateSection, useSettings } from "../settings/store";
import { trackPointer } from "../timeline/hooks";
import { shownSlot, VideoView } from "../video/VideoView";
import { VideoWindowButton } from "../video/VideoWindowButton";
import { Breakdown } from "./Breakdown";
import { NextCue } from "./NextCue";
import { TrackDetails } from "./TrackDetails";

export function LowerPanel() {
  const countdown = useSettings((state) => state.settings.cues.countdown);
  const breakdown = useSettings((state) => state.settings.layout.breakdown);
  const track = useDocument((state) =>
    state.document.tracks.find((one) => one.id === state.selectedTrackId),
  );
  const slot = shownSlot(track);
  if (track && slot) {
    return (
      <div className="lower-panel video-area" data-testid="video-area">
        <VideoView trackId={track.id} slot={slot} />
        <VideoWindowButton />
        {countdown ? <NextCue strip /> : null}
      </div>
    );
  }
  return (
    <div className="lower-panel">
      {countdown ? <NextCue /> : null}
      <div className="lower-panel-body">{breakdown ? <Breakdown /> : <TrackDetails />}</div>
    </div>
  );
}

const MIN_SHARE = 0.3;
const MAX_SHARE = 0.8;
const KEY_STEP = 0.05;

const clampShare = (share: number) =>
  Math.round(Math.min(MAX_SHARE, Math.max(MIN_SHARE, share)) * 1000) / 1000;

export function shareStyle(share: number): CSSProperties {
  return { "--timeline-fr": `${share}fr`, "--lower-fr": `${1 - share}fr` } as CSSProperties;
}

/** The edge between the waveform and the panel under it; drag it, or use the up and down keys. */
export function PanelDivider() {
  const { t } = useTranslation();
  const share = useSettings((state) => state.settings.layout.timelineShare);
  const save = (next: number) => void updateSection("layout", { timelineShare: next });

  const drag = (event: PointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    event.preventDefault();
    const handle = event.currentTarget;
    handle.focus();
    const shell = handle.closest<HTMLElement>(".shell");
    const above = shell?.querySelector('[data-testid="timeline"]')?.getBoundingClientRect();
    const below = shell?.querySelector('[data-testid="lower-panel"]')?.getBoundingClientRect();
    if (!shell || !above || !below) return;
    const total = above.height + below.height;
    if (total <= 0) return;
    let next = share;
    let moved = false;
    // The grid follows the pointer without a render; the setting is written on release.
    trackPointer(
      (move) => {
        moved = true;
        next = clampShare((move.clientY - above.top) / total);
        for (const [name, value] of Object.entries(shareStyle(next))) {
          shell.style.setProperty(name, String(value));
        }
      },
      (end) => {
        if (end.type === "pointercancel") next = share;
        for (const [name, value] of Object.entries(shareStyle(next))) {
          shell.style.setProperty(name, String(value));
        }
        if (next !== share) save(next);
        // A click keeps the keyboard for the arrows; after a drag they go back to the shortcuts.
        if (moved) handle.blur();
      },
    );
  };

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.shiftKey || event.altKey || event.ctrlKey || event.metaKey) return;
    const step = event.key === "ArrowUp" ? -KEY_STEP : event.key === "ArrowDown" ? KEY_STEP : 0;
    if (step === 0) return;
    event.preventDefault();
    event.stopPropagation();
    save(clampShare(share + step));
  };

  return (
    // biome-ignore lint/a11y/useSemanticElements: a drag handle, not a rule between sections
    <div
      role="separator"
      tabIndex={0}
      aria-orientation="horizontal"
      aria-label={t("layout.resizeWaveform")}
      aria-valuemin={MIN_SHARE * 100}
      aria-valuemax={MAX_SHARE * 100}
      aria-valuenow={Math.round(share * 100)}
      className="panel-divider"
      onPointerDown={drag}
      onKeyDown={onKeyDown}
    />
  );
}
