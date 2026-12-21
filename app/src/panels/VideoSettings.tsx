import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import {
  DEFAULT_SETTINGS,
  MAX_OVERLAY_FONT_SIZE,
  MIN_OVERLAY_FONT_SIZE,
  type NotesOverlaySettings,
  type OverlayAlign,
  type OverlayColor,
  type VideoSettings as Video,
} from "../backend/port";
import { updateSection, updateSettings, useSettings } from "../settings/store";
import { useShowMode } from "../show/showMode";
import { IntField } from "./IntField";
import "./settings.css";

const ALIGNS: OverlayAlign[] = ["top", "middle", "bottom"];
const COLORS: OverlayColor[] = ["cueType", "black", "white"];

const current = () => useSettings.getState().settings.video;
const saveNotes = (patch: Partial<NotesOverlaySettings>) =>
  void updateSection("video", { notesOverlay: { ...current().notesOverlay, ...patch } });
const saveWindowOverlay = (patch: Partial<Video["windowOverlay"]>) =>
  void updateSection("video", { windowOverlay: { ...current().windowOverlay, ...patch } });

/** `#RRGGBB` and the opacity in percent of a `#RRGGBB` or `#RRGGBBAA` colour. */
export function splitBackground(background: string): { colour: string; opacity: number } {
  const alpha = background.length === 9 ? Number.parseInt(background.slice(7), 16) : 255;
  return { colour: background.slice(0, 7), opacity: Math.round((alpha * 100) / 255) };
}

export function joinBackground(colour: string, opacity: number): string {
  const alpha = Math.round((opacity * 255) / 100);
  return `${colour.toUpperCase()}${alpha.toString(16).toUpperCase().padStart(2, "0")}`;
}

export function VideoSettings() {
  const { t } = useTranslation();
  const video = useSettings((state) => state.settings.video);
  const off = useShowMode((state) => state.on);
  const notes = video.notesOverlay;
  const { colour, opacity } = splitBackground(notes.background);

  // The native "change" fires once a colour is picked; React's onChange fires on every step.
  const picker = useRef<HTMLInputElement>(null);
  useEffect(() => {
    const input = picker.current;
    if (!input) return;
    const onPick = () => {
      const { colour: was, opacity: kept } = splitBackground(current().notesOverlay.background);
      if (input.value.toLowerCase() !== was.toLowerCase()) {
        saveNotes({ background: joinBackground(input.value, kept) });
      }
    };
    input.addEventListener("change", onPick);
    return () => input.removeEventListener("change", onPick);
  }, []);
  // Uncontrolled, for the native event above; follow a change made elsewhere (Restore Defaults).
  useEffect(() => {
    if (picker.current) picker.current.value = colour.toLowerCase();
  }, [colour]);

  const check = (label: string, checked: boolean, onChange: (checked: boolean) => void) => (
    <label className="settings-check">
      <input
        type="checkbox"
        checked={checked}
        disabled={off}
        onChange={(event) => onChange(event.target.checked)}
      />
      {label}
    </label>
  );

  return (
    <>
      <h3 className="settings-subtitle">{t("video.notesOverlay")}</h3>
      <div className="settings-list">
        {check(t("video.enabled"), notes.enabled, (enabled) => saveNotes({ enabled }))}
        <IntField
          label={t("video.fontSize")}
          value={notes.fontSize}
          min={MIN_OVERLAY_FONT_SIZE}
          max={MAX_OVERLAY_FONT_SIZE}
          disabled={off}
          onSave={(fontSize) => saveNotes({ fontSize })}
        />
        {check(t("video.fit"), notes.fit, (fit) => saveNotes({ fit }))}
        <label className="field settings-narrow">
          {t("video.align")}
          <select
            value={notes.align}
            disabled={off}
            onChange={(event) => saveNotes({ align: event.target.value as OverlayAlign })}
          >
            {ALIGNS.map((align) => (
              <option key={align} value={align}>
                {t(`video.aligns.${align}`)}
              </option>
            ))}
          </select>
        </label>
        <label className="field settings-narrow">
          {t("video.color")}
          <select
            value={notes.color}
            disabled={off}
            onChange={(event) => saveNotes({ color: event.target.value as OverlayColor })}
          >
            {COLORS.map((color) => (
              <option key={color} value={color}>
                {t(`video.colors.${color}`)}
              </option>
            ))}
          </select>
        </label>
        {check(t("video.showCueId"), notes.showCueId, (showCueId) => saveNotes({ showCueId }))}
        <label className="field settings-narrow">
          {t("video.background")}
          <input ref={picker} type="color" defaultValue={colour.toLowerCase()} disabled={off} />
        </label>
        <IntField
          label={t("video.opacity")}
          value={opacity}
          min={0}
          max={100}
          disabled={off}
          onSave={(next) => saveNotes({ background: joinBackground(colour, next) })}
        />
      </div>

      <h3 className="settings-subtitle">{t("video.window")}</h3>
      <div className="settings-list">
        <p className="settings-hint">{t("video.windowHint")}</p>
        {check(t("video.windowTimecode"), video.windowOverlay.timecode, (timecode) =>
          saveWindowOverlay({ timecode }),
        )}
        {check(t("video.windowCountdown"), video.windowOverlay.countdown, (countdown) =>
          saveWindowOverlay({ countdown }),
        )}
        {check(t("video.windowLogo"), video.windowOverlay.logo, (logo) =>
          saveWindowOverlay({ logo }),
        )}
      </div>

      <button
        type="button"
        className="button settings-restore"
        disabled={off}
        // The window's place is not shown here, so it is kept.
        onClick={() =>
          void updateSettings({
            video: { ...structuredClone(DEFAULT_SETTINGS.video), window: current().window },
          })
        }
      >
        {t("settings.restore")}
      </button>
    </>
  );
}
