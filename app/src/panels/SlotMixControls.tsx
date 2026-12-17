import { useSyncExternalStore } from "react";
import { useTranslation } from "react-i18next";
import { type AuxState, MIN_SLOT_GAIN_DB, type VideoSlot } from "../backend/port";
import { useServices } from "../services";
import { useEngineStatus } from "../transport/engineStatus";
import "./tracks.css";

export function gainText(db: number, silent: string): string {
  if (db <= MIN_SLOT_GAIN_DB) return silent;
  return `${db < 0 ? "−" : ""}${Math.abs(db)} dB`;
}

// `onCommit` comes once, when the thumb is let go, so a drag is one edit.
export function SlotVolume(props: {
  label: string;
  value: number;
  disabled: boolean;
  onInput(db: number): void;
  onCommit?(): void;
}) {
  const { t } = useTranslation();
  const { label, value, disabled, onInput, onCommit } = props;
  return (
    <span className="slot-volume">
      <input
        type="range"
        min={MIN_SLOT_GAIN_DB}
        max={0}
        step={0.5}
        value={value}
        aria-label={label}
        aria-valuetext={gainText(value, t("video.silent"))}
        disabled={disabled}
        onChange={(event) => onInput(Number(event.target.value))}
        onPointerUp={onCommit}
        onKeyUp={onCommit}
        onBlur={onCommit}
      />
      <span className="slot-volume-value tabular">{gainText(value, t("video.silent"))}</span>
    </span>
  );
}

// The engine speaks only of the loaded track.
export function useAuxState(trackId: string, slot: VideoSlot): AuxState | null {
  const { transport } = useServices();
  const loaded = useSyncExternalStore(transport.subscribe, () => transport.getState().trackId);
  const state = useEngineStatus((status) => status.status?.aux?.[slot === "aux1" ? 0 : 1] ?? null);
  return loaded === trackId ? state : null;
}

export function SlotNotice({ state }: { state: AuxState | null }) {
  const { t } = useTranslation();
  if (state?.state === "failed") {
    return <span className="slot-notice">{t(`video.failed.${state.reason}`)}</span>;
  }
  if (state?.state === "preparing") {
    return (
      <span className="slot-notice">
        {t("video.preparing", {
          percent: Math.min(100, Math.max(0, Math.floor(state.progress * 100))),
        })}
      </span>
    );
  }
  return null;
}
