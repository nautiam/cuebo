import { Pause, Play, RotateCcw, Settings, SkipBack, SkipForward } from "lucide-react";
import { useRef } from "react";
import { useTranslation } from "react-i18next";
import { useDocument } from "../document/store";
import { useServices } from "../services";
import { updateSettings, useSettings } from "../settings/store";
import { runAction } from "../shortcuts/actions";
import { formatDuration } from "../timecode/labels";
import { nearestFrameSample } from "../timecode/timecode";
import { useSelectedTrackTiming, useTransportState } from "../transport/hooks";
import "./transport.css";
import { useUi } from "./ui";

export function TransportBar() {
  const { t } = useTranslation();
  const services = useServices();
  const { transport } = services;
  const { status, positionSamples, engine } = useTransportState();
  const timing = useSelectedTrackTiming();
  const track = useDocument((state) => state.document.tracks.find((t) => t.id === timing?.id));
  const returnToStart = useSettings((state) => state.settings.returnToStartOnStop);

  const first = timing ? -timing.preRollSamples : 0;
  const last = timing?.frames ?? 0;
  const position = Math.min(Math.max(positionSamples, first), last);
  const sampleRate = timing?.sampleRate ?? 1;
  const playing = status === "playing";
  // Read on pointerdown: the blur of a label cell that follows may already restart the music.
  const pausePressed = useRef<boolean | null>(null);

  return (
    <>
      <button
        type="button"
        className="icon-button"
        aria-label={t("transport.settings")}
        title={t("transport.settings")}
        onClick={() => useUi.setState({ settingsOpen: true })}
      >
        <Settings size={16} aria-hidden="true" />
      </button>

      <div className="transport-buttons">
        <button
          type="button"
          className="icon-button"
          aria-label={t("transport.toStart")}
          title={t("transport.toStart")}
          disabled={!timing}
          onClick={() => runAction("toTrackStart", services)}
        >
          <SkipBack size={16} aria-hidden="true" />
        </button>
        <button
          type="button"
          className="icon-button"
          aria-label={t("transport.toEnd")}
          title={t("transport.toEnd")}
          disabled={last === 0}
          onClick={() => runAction("toTrackEnd", services)}
        >
          <SkipForward size={16} aria-hidden="true" />
        </button>
        <button
          type="button"
          className="transport-play"
          aria-label={playing ? t("transport.pause") : t("transport.play")}
          disabled={last === 0}
          onPointerDown={() => {
            pausePressed.current = playing;
          }}
          onClick={(event) => {
            // A key press has no pointerdown before it (detail 0), so a stale value is skipped.
            const pause = event.detail > 0 ? (pausePressed.current ?? playing) : playing;
            pausePressed.current = null;
            if (pause) transport.pause();
            else transport.play();
          }}
        >
          {playing ? <Pause size={18} aria-hidden="true" /> : <Play size={18} aria-hidden="true" />}
        </button>
        <button
          type="button"
          className="icon-button"
          aria-label={t("transport.returnToStart")}
          title={t("transport.returnToStart")}
          aria-pressed={returnToStart}
          onClick={() => void updateSettings({ returnToStartOnStop: !returnToStart })}
        >
          <RotateCcw size={16} aria-hidden="true" />
        </button>
      </div>

      <div className="transport-progress">
        <span className="tabular" data-testid="elapsed">
          {formatDuration(Math.floor(position / sampleRate))}
        </span>
        <div className="transport-track">
          <span className="transport-name">{track?.name}</span>
          <input
            type="range"
            aria-label={t("transport.position")}
            min={first}
            max={last}
            step={1}
            value={position}
            disabled={first === last}
            onChange={(event) => {
              if (!track) return;
              const sample = Number(event.target.value);
              transport.seek(nearestFrameSample(sample, sampleRate, track.frameRate));
            }}
          />
        </div>
        <span className="tabular" data-testid="remaining">
          {formatDuration(Math.ceil((last - position) / sampleRate))}
        </span>
      </div>

      {engine === "audio" ? null : (
        <span className="transport-notice">{t("transport.noEngine")}</span>
      )}
    </>
  );
}
