import i18n from "i18next";
import { ChevronDown, ChevronUp } from "lucide-react";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import {
  DEFAULT_SETTINGS,
  type FrameRate,
  type Language,
  type RowHeight,
  type Settings,
  type TrackNumbering,
} from "../backend/port";
import { Modal } from "../components/Modal";
import { formatSeconds, parseSeconds } from "../document/cueText";
import { parsePreRoll } from "../document/model";
import { resolveLanguage } from "../i18n";
import { updateSection, updateSettings, useSettings } from "../settings/store";
import { rateOptionLabel } from "../timecode/labels";
import { FRAME_RATES } from "../timecode/timecode";
import "./settings.css";
import { useUi } from "./ui";

type Section = "cues" | "tracks" | "language";
const SECTIONS: Section[] = ["cues", "tracks", "language"];

export function SettingsDialog() {
  const open = useUi((state) => state.settingsOpen);
  return open ? <SettingsBody /> : null;
}

function SettingsBody() {
  const { t } = useTranslation();
  const [section, setSection] = useState<Section>("cues");
  const loadFailed = useSettings((state) => state.loadFailed);
  const saveFailed = useSettings((state) => state.saveFailed);
  const close = () => useUi.setState({ settingsOpen: false });

  return (
    <Modal
      wide
      title={t("settings.title")}
      onCancel={close}
      actions={
        <button type="button" className="button button-primary" onClick={close}>
          {t("settings.done")}
        </button>
      }
    >
      {loadFailed ? <p className="settings-problem">{t("settings.loadFailed")}</p> : null}
      {saveFailed ? <p className="settings-problem">{t("settings.saveFailed")}</p> : null}
      <div className="settings">
        <div className="settings-sections" role="tablist" aria-orientation="vertical">
          {SECTIONS.map((name) => (
            <button
              key={name}
              type="button"
              role="tab"
              id={`settings-tab-${name}`}
              aria-selected={section === name}
              aria-controls="settings-panel"
              onClick={() => setSection(name)}
            >
              {t(`settings.${name}`)}
            </button>
          ))}
        </div>
        <div
          className="settings-panel"
          role="tabpanel"
          id="settings-panel"
          aria-labelledby={`settings-tab-${section}`}
        >
          {section === "cues" ? (
            <CueSettings />
          ) : section === "tracks" ? (
            <TrackDefaults />
          ) : (
            <LanguageChoice />
          )}
        </div>
      </div>
    </Modal>
  );
}

function RestoreDefaults({ onClick }: { onClick: () => void }) {
  const { t } = useTranslation();
  return (
    <button type="button" className="button settings-restore" onClick={onClick}>
      {t("settings.restore")}
    </button>
  );
}

function Check(props: { label: string; checked: boolean; onChange(checked: boolean): void }) {
  return (
    <label className="settings-check">
      <input
        type="checkbox"
        checked={props.checked}
        onChange={(event) => props.onChange(event.target.checked)}
      />
      {props.label}
    </label>
  );
}

const ROW_HEIGHTS: RowHeight[] = ["small", "medium", "large"];
const NUMBERINGS: TrackNumbering[] = ["numberAndName", "numberOnly", "nameOnly"];

function CueSettings() {
  const { t } = useTranslation();
  const cues = useSettings((state) => state.settings.cues);
  const returnToStart = useSettings((state) => state.settings.returnToStartOnStop);
  const set = (patch: Partial<Settings["cues"]>) => void updateSection("cues", patch);
  const fadeOf = (seconds: number | null) => (seconds === null ? "" : formatSeconds(seconds));
  const [fadeText, setFadeText] = useState(fadeOf(cues.defaultFadeSeconds));
  const fade = parseSeconds(fadeText);
  // Saved when the field is left or on Enter; a refused text goes back to what is saved.
  const saveFade = () => {
    if (fade.ok) {
      if (fade.value !== cues.defaultFadeSeconds) set({ defaultFadeSeconds: fade.value });
    } else {
      setFadeText(fadeOf(cues.defaultFadeSeconds));
    }
  };

  const columns = cues.columns;
  const moveColumn = (index: number, step: -1 | 1) => {
    const next = [...columns];
    const [moved] = next.splice(index, 1);
    if (!moved) return;
    next.splice(index + step, 0, moved);
    set({ columns: next });
  };
  const columnName = (id: string) => t(`cueList.columns.${id}`);

  return (
    <>
      <div className="settings-list">
        <Check
          label={t("settings.cueOptions.labelOnCreate")}
          checked={cues.labelOnCreate}
          onChange={(labelOnCreate) => set({ labelOnCreate })}
        />
        <fieldset className="settings-choices settings-inline">
          <legend>{t("settings.cueOptions.whileLabelling")}</legend>
          {[false, true].map((pause) => (
            <label key={String(pause)}>
              <input
                type="radio"
                name="settings-labelling"
                checked={cues.pauseWhileLabelling === pause}
                onChange={() => set({ pauseWhileLabelling: pause })}
              />
              {t(pause ? "settings.cueOptions.pause" : "settings.cueOptions.keepPlaying")}
            </label>
          ))}
        </fieldset>
        <label className="field settings-narrow">
          {t("settings.cueOptions.defaultFade")}
          <input
            type="text"
            inputMode="decimal"
            className="tabular"
            value={fadeText}
            placeholder={t("settings.cueOptions.noFade")}
            aria-invalid={!fade.ok}
            onChange={(event) => setFadeText(event.target.value)}
            onBlur={saveFade}
            onKeyDown={(event) => {
              if (event.key === "Enter") saveFade();
            }}
          />
          {!fade.ok ? (
            <span className="field-error">{t("settings.cueOptions.fadeError")}</span>
          ) : null}
        </label>
        <Check
          label={t("settings.cueOptions.countdown")}
          checked={cues.countdown}
          onChange={(countdown) => set({ countdown })}
        />
        <Check
          label={t("transport.returnToStart")}
          checked={returnToStart}
          onChange={(on) => void updateSettings({ returnToStartOnStop: on })}
        />
        <Check
          label={t("settings.cueOptions.autoScroll")}
          checked={cues.autoScroll}
          onChange={(autoScroll) => set({ autoScroll })}
        />
        <Check
          label={t("settings.cueOptions.playheadFollowsDrag")}
          checked={cues.playheadFollowsDrag}
          onChange={(playheadFollowsDrag) => set({ playheadFollowsDrag })}
        />
        <label className="field settings-narrow">
          {t("settings.cueOptions.rowHeight")}
          <select
            value={cues.rowHeight}
            onChange={(event) => set({ rowHeight: event.target.value as RowHeight })}
          >
            {ROW_HEIGHTS.map((height) => (
              <option key={height} value={height}>
                {t(`settings.cueOptions.rowHeights.${height}`)}
              </option>
            ))}
          </select>
        </label>
        <div className="field">
          <span id="settings-columns">{t("settings.cueOptions.columns")}</span>
          <ul className="settings-columns" aria-labelledby="settings-columns">
            {columns.map((column, index) => (
              <li key={column.id}>
                <input
                  type="checkbox"
                  aria-label={columnName(column.id)}
                  checked={column.shown}
                  onChange={(event) =>
                    set({
                      columns: columns.map((other) =>
                        other.id === column.id ? { ...other, shown: event.target.checked } : other,
                      ),
                    })
                  }
                />
                <span className="settings-column-name">{columnName(column.id)}</span>
                <button
                  type="button"
                  className="icon-button"
                  disabled={index === 0}
                  aria-label={t("settings.cueOptions.moveUp", { column: columnName(column.id) })}
                  onClick={() => moveColumn(index, -1)}
                >
                  <ChevronUp size={16} aria-hidden />
                </button>
                <button
                  type="button"
                  className="icon-button"
                  disabled={index === columns.length - 1}
                  aria-label={t("settings.cueOptions.moveDown", { column: columnName(column.id) })}
                  onClick={() => moveColumn(index, 1)}
                >
                  <ChevronDown size={16} aria-hidden />
                </button>
              </li>
            ))}
          </ul>
          <div className="settings-buttons">
            <button
              type="button"
              className="button"
              onClick={() => {
                const shown = new Map(columns.map((column) => [column.id, column.shown]));
                set({
                  columns: DEFAULT_SETTINGS.cues.columns.map((column) => ({
                    id: column.id,
                    shown: shown.get(column.id) ?? column.shown,
                  })),
                });
              }}
            >
              {t("settings.cueOptions.resetOrder")}
            </button>
            <button type="button" className="button" onClick={() => set({ columnWidths: {} })}>
              {t("settings.cueOptions.resetWidths")}
            </button>
          </div>
        </div>
      </div>
      <RestoreDefaults
        onClick={() => {
          setFadeText(fadeOf(DEFAULT_SETTINGS.cues.defaultFadeSeconds));
          void updateSettings({
            returnToStartOnStop: DEFAULT_SETTINGS.returnToStartOnStop,
            cues: structuredClone(DEFAULT_SETTINGS.cues),
          });
        }}
      />
    </>
  );
}

function TrackDefaults() {
  const { t } = useTranslation();
  const defaults = useSettings((state) => state.settings.trackDefaults);
  const tracks = useSettings((state) => state.settings.tracks);
  const [preRollText, setPreRollText] = useState(String(defaults.preRollSeconds));
  const preRoll = parsePreRoll(preRollText);

  return (
    <>
      <p className="settings-hint">{t("settings.tracksHint")}</p>
      <div className="field-row settings-fields">
        <label className="field">
          {t("settings.frameRate")}
          <select
            value={defaults.frameRate}
            onChange={(event) =>
              void updateSettings({
                trackDefaults: { ...defaults, frameRate: event.target.value as FrameRate },
              })
            }
          >
            {FRAME_RATES.map((rate) => (
              <option key={rate} value={rate}>
                {rateOptionLabel(rate)}
              </option>
            ))}
          </select>
        </label>
        <label className="field">
          {t("settings.preRoll")}
          <input
            type="text"
            inputMode="decimal"
            className="tabular"
            value={preRollText}
            aria-invalid={preRoll === null}
            onChange={(event) => {
              setPreRollText(event.target.value);
              const seconds = parsePreRoll(event.target.value);
              if (seconds !== null) {
                void updateSettings({ trackDefaults: { ...defaults, preRollSeconds: seconds } });
              }
            }}
          />
        </label>
      </div>
      {preRoll === null ? <p className="field-error">{t("trackDialog.preRollError")}</p> : null}
      <div className="settings-list">
        <label className="field settings-narrow">
          {t("settings.trackNumbering")}
          <select
            value={tracks.numbering}
            onChange={(event) =>
              void updateSection("tracks", { numbering: event.target.value as TrackNumbering })
            }
          >
            {NUMBERINGS.map((numbering) => (
              <option key={numbering} value={numbering}>
                {t(`settings.numbering.${numbering}`)}
              </option>
            ))}
          </select>
        </label>
        <Check
          label={t("settings.skipToStart")}
          checked={tracks.skipToStartOnChange}
          onChange={(skipToStartOnChange) => void updateSection("tracks", { skipToStartOnChange })}
        />
      </div>
      <RestoreDefaults
        onClick={() => {
          setPreRollText(String(DEFAULT_SETTINGS.trackDefaults.preRollSeconds));
          void updateSettings({
            trackDefaults: { ...DEFAULT_SETTINGS.trackDefaults },
            tracks: { ...DEFAULT_SETTINGS.tracks },
          });
        }}
      />
    </>
  );
}

function LanguageChoice() {
  const { t } = useTranslation();
  const language = useSettings((state) => state.settings.language);
  const choose = (next: Language | null) => {
    void updateSettings({ language: next });
    void i18n.changeLanguage(resolveLanguage(next, navigator.language));
  };
  const choices: [Language | null, string][] = [
    ["en", t("settings.english")],
    ["vi", t("settings.vietnamese")],
    [null, t("settings.system")],
  ];

  return (
    <>
      <fieldset className="settings-choices">
        <legend>{t("settings.language")}</legend>
        {choices.map(([value, label]) => (
          <label key={value ?? "system"}>
            <input
              type="radio"
              name="settings-language"
              checked={language === value}
              onChange={() => choose(value)}
            />
            {label}
          </label>
        ))}
      </fieldset>
      <RestoreDefaults onClick={() => choose(DEFAULT_SETTINGS.language)} />
    </>
  );
}
