import { useTranslation } from "react-i18next";
import { isVideoFile, type MediaRef, type VideoSlot } from "../backend/port";
import { MAX_VIDEO_OFFSET_SECONDS } from "../document/model";
import { useServices } from "../services";
import { SlotNotice, SlotVolume, useAuxState } from "./SlotMixControls";

const DECIMAL = /^-?\d+(?:[.,]\d+)?$/;

/** Seconds from the text of the offset field, held in −3600..3600; null when it does not read. */
export function parseVideoOffset(text: string): number | null {
  const trimmed = text.trim();
  if (!DECIMAL.test(trimmed)) return null;
  const seconds = Number(trimmed.replace(",", "."));
  return Math.min(MAX_VIDEO_OFFSET_SECONDS, Math.max(-MAX_VIDEO_OFFSET_SECONDS, seconds));
}

/** What the dialog keeps for Media 2 or 3 until Done. */
export interface SlotDraft {
  path: string | null;
  offsetText: string;
  hidden: boolean;
  gainDb: number;
  muted: boolean;
  /** Picked in the file dialog: trusted on Done even when the project already named it. */
  picked: boolean;
}

export function slotDraft(media: MediaRef | null): SlotDraft {
  return {
    path: media?.absolutePath ?? null,
    offsetText: String(media?.offsetSeconds ?? 0),
    hidden: media?.hidden ?? false,
    gainDb: media?.gainDb ?? 0,
    muted: media?.muted ?? false,
    picked: false,
  };
}

/** Media 2 or 3 of the track dialog: the file, its offset, its sound, and whether it is shown. */
export function MediaSlotRow(props: {
  slot: VideoSlot;
  /** The track being edited; none while adding one. */
  trackId: string | null;
  draft: SlotDraft;
  disabled: boolean;
  onChange(next: SlotDraft): void;
}) {
  const { slot, trackId, draft, disabled, onChange } = props;
  const n = slot === "aux1" ? 2 : 3;
  const { t } = useTranslation();
  const { backend } = useServices();
  const aux = useAuxState(trackId ?? "", slot);
  const offsetOk = parseVideoOffset(draft.offsetText) !== null;
  const choose = async () => {
    const picked = await backend.pickSlotFile();
    if (picked) onChange({ ...draft, path: picked, picked: true });
  };
  return (
    <fieldset className="field video-slot">
      <legend>{t("video.slot", { n })}</legend>
      <div className="file-row">
        <span title={draft.path ?? undefined}>
          {draft.path ? backend.fileName(draft.path) : t("video.noFile")}
        </span>
        <button
          type="button"
          className="button"
          aria-label={t("video.choose", { n })}
          disabled={disabled}
          onClick={() => void choose().catch((reason) => console.error("pick slot file", reason))}
        >
          {t("trackDialog.chooseFile")}
        </button>
        <button
          type="button"
          className="button"
          aria-label={t("video.removeSlot", { n })}
          disabled={disabled || draft.path === null}
          onClick={() => onChange({ ...draft, path: null })}
        >
          {t("video.remove")}
        </button>
      </div>
      <div className="field-row">
        <label className="field">
          {t("video.offset")}
          <input
            type="text"
            inputMode="decimal"
            className="tabular"
            value={draft.offsetText}
            disabled={disabled}
            aria-invalid={!offsetOk}
            onChange={(event) => onChange({ ...draft, offsetText: event.target.value })}
          />
        </label>
        {draft.path !== null && isVideoFile(draft.path) ? (
          <label className="settings-check">
            <input
              type="checkbox"
              checked={!draft.hidden}
              disabled={disabled}
              onChange={(event) => onChange({ ...draft, hidden: !event.target.checked })}
            />
            {t("video.shown")}
          </label>
        ) : null}
      </div>
      <div className="field-row slot-mix">
        <SlotVolume
          label={t("video.volumeOf", { n })}
          value={draft.gainDb}
          disabled={disabled}
          onInput={(gainDb) => onChange({ ...draft, gainDb })}
        />
        <label className="settings-check">
          <input
            type="checkbox"
            checked={draft.muted}
            aria-label={t("video.muteOf", { n })}
            disabled={disabled}
            onChange={(event) => onChange({ ...draft, muted: event.target.checked })}
          />
          {t("video.mute")}
        </label>
      </div>
      {offsetOk ? null : <p className="field-error">{t("video.offsetError")}</p>}
      {draft.path !== null && !draft.picked ? <SlotNotice state={aux} /> : null}
    </fieldset>
  );
}
