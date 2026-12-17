import { useTranslation } from "react-i18next";
import type { MediaRef } from "../backend/port";
import { MAX_VIDEO_OFFSET_SECONDS } from "../document/model";
import { useServices } from "../services";

const DECIMAL = /^-?\d+(?:[.,]\d+)?$/;

/** Seconds from the text of the offset field, held in −3600..3600; null when it does not read. */
export function parseVideoOffset(text: string): number | null {
  const trimmed = text.trim();
  if (!DECIMAL.test(trimmed)) return null;
  const seconds = Number(trimmed.replace(",", "."));
  return Math.min(MAX_VIDEO_OFFSET_SECONDS, Math.max(-MAX_VIDEO_OFFSET_SECONDS, seconds));
}

/** What the dialog keeps for a video slot until Done. */
export interface VideoDraft {
  path: string | null;
  offsetText: string;
  hidden: boolean;
  /** Picked in the file dialog: trusted on Done even when the project already named it. */
  picked: boolean;
}

export function videoDraft(media: MediaRef | null): VideoDraft {
  return {
    path: media?.absolutePath ?? null,
    offsetText: String(media?.offsetSeconds ?? 0),
    hidden: media?.hidden ?? false,
    picked: false,
  };
}

/** Video 1 or Video 2 of the track dialog: the file, its offset, and whether it is shown. */
export function VideoSlotRow(props: {
  n: 1 | 2;
  draft: VideoDraft;
  disabled: boolean;
  onChange(next: VideoDraft): void;
}) {
  const { n, draft, disabled, onChange } = props;
  const { t } = useTranslation();
  const { backend } = useServices();
  const offsetOk = parseVideoOffset(draft.offsetText) !== null;
  const choose = async () => {
    const picked = await backend.pickVideoFile();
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
          onClick={() => void choose().catch((reason) => console.error("pick video", reason))}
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
        <label className="settings-check">
          <input
            type="checkbox"
            checked={!draft.hidden}
            disabled={disabled}
            onChange={(event) => onChange({ ...draft, hidden: !event.target.checked })}
          />
          {t("video.shown")}
        </label>
      </div>
      {offsetOk ? null : <p className="field-error">{t("video.offsetError")}</p>}
    </fieldset>
  );
}
