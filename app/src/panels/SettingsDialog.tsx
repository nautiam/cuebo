import i18n from "i18next";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { DEFAULT_SETTINGS, type FrameRate, type Language } from "../backend/port";
import { Modal } from "../components/Modal";
import { parsePreRoll } from "../document/model";
import { resolveLanguage } from "../i18n";
import { updateSettings, useSettings } from "../settings/store";
import { rateOptionLabel } from "../timecode/labels";
import { FRAME_RATES } from "../timecode/timecode";
import "./settings.css";
import { useUi } from "./ui";

type Section = "tracks" | "language";
const SECTIONS: Section[] = ["tracks", "language"];

export function SettingsDialog() {
  const open = useUi((state) => state.settingsOpen);
  return open ? <SettingsBody /> : null;
}

function SettingsBody() {
  const { t } = useTranslation();
  const [section, setSection] = useState<Section>("tracks");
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
          {section === "tracks" ? <TrackDefaults /> : <LanguageChoice />}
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

function TrackDefaults() {
  const { t } = useTranslation();
  const defaults = useSettings((state) => state.settings.trackDefaults);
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
      <RestoreDefaults
        onClick={() => {
          setPreRollText(String(DEFAULT_SETTINGS.trackDefaults.preRollSeconds));
          void updateSettings({ trackDefaults: { ...DEFAULT_SETTINGS.trackDefaults } });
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
