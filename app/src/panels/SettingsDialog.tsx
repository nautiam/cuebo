import i18n from "i18next";
import { ChevronDown, ChevronUp } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  type BackendError,
  DEFAULT_SETTINGS,
  errorText,
  type FrameRate,
  type Language,
  type RowHeight,
  type Settings,
  type TrackNumbering,
} from "../backend/port";
import { Modal } from "../components/Modal";
import { formatSeconds, parseSeconds } from "../document/cueText";
import { parsePreRoll } from "../document/model";
import { END_OF_TRACK } from "../document/nextTrack";
import { resolveLanguage } from "../i18n";
import type { BackupResult } from "../project/backup";
import { useSession } from "../project/session";
import { useServices } from "../services";
import { updateSection, updateSettings, useSettings } from "../settings/store";
import { rateOptionLabel } from "../timecode/labels";
import { FRAME_RATES } from "../timecode/timecode";
import { AudioSettings } from "./AudioSettings";
import "./settings.css";
import { OscSettings } from "./OscSettings";
import { ShortcutSettings } from "./ShortcutSettings";
import { TimecodeSettings } from "./TimecodeSettings";
import { useUi } from "./ui";
import { VideoSettings } from "./VideoSettings";

type Section =
  | "cues"
  | "tracks"
  | "shortcuts"
  | "backup"
  | "audioOutput"
  | "timecode"
  | "osc"
  | "video"
  | "language";
const SECTIONS: Section[] = [
  "cues",
  "tracks",
  "shortcuts",
  "backup",
  "audioOutput",
  "timecode",
  "osc",
  "video",
  "language",
];

export function SettingsDialog() {
  const open = useUi((state) => state.settingsOpen);
  return open ? <SettingsBody /> : null;
}

function SettingsBody() {
  const { t } = useTranslation();
  const [section, setSection] = useState<Section>(() => useUi.getState().settingsSection ?? "cues");
  const loadFailed = useSettings((state) => state.loadFailed);
  const saveFailed = useSettings((state) => state.saveFailed);
  const close = () => useUi.setState({ settingsOpen: false, settingsSection: null });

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
        <div
          className="settings-sections"
          role="tablist"
          aria-orientation="vertical"
          onKeyDown={(event) => {
            const at = SECTIONS.indexOf(section);
            const to =
              event.key === "ArrowDown"
                ? (at + 1) % SECTIONS.length
                : event.key === "ArrowUp"
                  ? (at - 1 + SECTIONS.length) % SECTIONS.length
                  : event.key === "Home"
                    ? 0
                    : event.key === "End"
                      ? SECTIONS.length - 1
                      : null;
            const next = to === null ? undefined : SECTIONS[to];
            if (!next) return;
            event.preventDefault();
            setSection(next);
            document.getElementById(`settings-tab-${next}`)?.focus();
          }}
        >
          {SECTIONS.map((name) => (
            <button
              key={name}
              type="button"
              role="tab"
              id={`settings-tab-${name}`}
              aria-selected={section === name}
              aria-controls="settings-panel"
              tabIndex={section === name ? 0 : -1}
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
          ) : section === "shortcuts" ? (
            <ShortcutSettings />
          ) : section === "backup" ? (
            <BackupSettings />
          ) : section === "audioOutput" ? (
            <AudioSettings />
          ) : section === "timecode" ? (
            <TimecodeSettings />
          ) : section === "osc" ? (
            <OscSettings />
          ) : section === "video" ? (
            <VideoSettings />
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

function asError(reason: unknown): BackendError {
  if (typeof reason === "object" && reason !== null && "code" in reason) {
    return reason as BackendError;
  }
  return { code: "io", message: reason instanceof Error ? reason.message : String(reason) };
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
  const columnName = (id: string) =>
    id === "trigger" ? t("settings.cueOptions.triggerColumns") : t(`cueList.columns.${id}`);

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
              if (event.key !== "Enter") return;
              // Enter keeps the field's own meaning: it does not press the dialog's button.
              event.preventDefault();
              saveFade();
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
  // Each good keystroke is saved already; a refused text goes back to that.
  const leavePreRoll = () => {
    if (preRoll === null) setPreRollText(String(defaults.preRollSeconds));
  };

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
            onBlur={leavePreRoll}
            onKeyDown={(event) => {
              if (event.key !== "Enter") return;
              // Enter keeps the field's own meaning: it does not press the dialog's button.
              event.preventDefault();
              leavePreRoll();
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
        <fieldset className="settings-choices">
          <legend>{t("endOfTrack.label")}</legend>
          {END_OF_TRACK.map((choice) => (
            <label key={choice}>
              <input
                type="radio"
                name="settings-end-of-track"
                checked={(tracks.endOfTrack ?? "stop") === choice}
                onChange={() => void updateSection("tracks", { endOfTrack: choice })}
              />
              {t(`endOfTrack.${choice}`)}
            </label>
          ))}
        </fieldset>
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

const WHOLE = /^\d+$/;

// A whole number from `low` to `high`, or null: the settings file holds these as integers.
function wholeNumber(text: string, low: number, high: number): number | null {
  const trimmed = text.trim();
  if (!WHOLE.test(trimmed)) return null;
  const value = Number(trimmed);
  return value >= low && value <= high ? value : null;
}

function BackupSettings() {
  const { t } = useTranslation();
  const { backend, backups } = useServices();
  const backup = useSettings((state) => state.settings.backup);
  const projectOpen = useSession((state) => state.screen === "project");
  const [folder, setFolder] = useState<string | null>(null);
  const [everyText, setEveryText] = useState(String(backup.intervalMinutes));
  const [keepText, setKeepText] = useState(String(backup.keep));
  const [result, setResult] = useState<BackupResult | null>(null);
  const [busy, setBusy] = useState(false);
  const set = (patch: Partial<Settings["backup"]>) => void updateSection("backup", patch);

  const showFolder = useCallback(async () => {
    try {
      setFolder(await backend.backupFolder());
    } catch {
      setFolder(null);
    }
  }, [backend]);
  useEffect(() => void showFolder(), [showFolder]);
  // The folder in use is the shell's to say, so it is asked again after each change.
  const setFolderChoice = async (next: string | null) => {
    await updateSection("backup", { folder: next });
    await showFolder();
  };

  const every = wholeNumber(everyText, 1, 120);
  const keep = wholeNumber(keepText, 1, 200);
  const saveEvery = () => {
    if (every !== null && every !== backup.intervalMinutes) set({ intervalMinutes: every });
    else if (every === null) setEveryText(String(backup.intervalMinutes));
  };
  const saveKeep = () => {
    if (keep !== null && keep !== backup.keep) set({ keep });
    else if (keep === null) setKeepText(String(backup.keep));
  };

  const [pickFailure, setPickFailure] = useState<string | null>(null);
  const change = async () => {
    setPickFailure(null);
    let picked: string | null;
    try {
      picked = await backend.pickFolder();
    } catch (reason) {
      const failure = asError(reason);
      setPickFailure(errorText(failure, t(`errors.${failure.code}`)));
      return;
    }
    if (picked) await setFolderChoice(picked);
  };

  const backUpNow = async () => {
    setBusy(true);
    setResult(null);
    try {
      setResult(await backups.runNow());
    } finally {
      setBusy(false);
    }
  };

  return (
    <>
      <div className="settings-list">
        <Check
          label={t("settings.backupOptions.enabled")}
          checked={backup.enabled}
          onChange={(enabled) => set({ enabled })}
        />
        <label className="field settings-narrow">
          {t("settings.backupOptions.every")}
          <input
            type="text"
            inputMode="numeric"
            className="tabular"
            disabled={!backup.enabled}
            value={everyText}
            aria-invalid={every === null}
            onChange={(event) => setEveryText(event.target.value)}
            onBlur={saveEvery}
            onKeyDown={(event) => {
              if (event.key !== "Enter") return;
              event.preventDefault();
              saveEvery();
            }}
          />
          {every === null ? (
            <span className="field-error">{t("settings.backupOptions.everyError")}</span>
          ) : null}
        </label>
        <label className="field settings-narrow">
          {t("settings.backupOptions.keep")}
          <input
            type="text"
            inputMode="numeric"
            className="tabular"
            disabled={!backup.enabled}
            value={keepText}
            aria-invalid={keep === null}
            onChange={(event) => setKeepText(event.target.value)}
            onBlur={saveKeep}
            onKeyDown={(event) => {
              if (event.key !== "Enter") return;
              event.preventDefault();
              saveKeep();
            }}
          />
          {keep === null ? (
            <span className="field-error">{t("settings.backupOptions.keepError")}</span>
          ) : null}
        </label>
        <fieldset className="settings-choices">
          <legend>{t("settings.backupOptions.folder")}</legend>
          <span className="settings-path">{folder}</span>
          {pickFailure ? (
            <p className="field-error" role="alert">
              {t("settings.backupOptions.pickFailed", { reason: pickFailure })}
            </p>
          ) : null}
          <div className="settings-buttons">
            <button type="button" className="button" onClick={() => void change()}>
              {t("settings.backupOptions.change")}
            </button>
            <button
              type="button"
              className="button"
              disabled={backup.folder === null}
              onClick={() => void setFolderChoice(null)}
            >
              {t("settings.backupOptions.useDefault")}
            </button>
          </div>
        </fieldset>
        <div className="field">
          <div className="settings-buttons">
            <button
              type="button"
              className="button"
              disabled={!projectOpen || busy}
              onClick={() => void backUpNow()}
            >
              {t("settings.backupOptions.now")}
            </button>
          </div>
          {result?.ok ? (
            <p className="settings-path" role="status">
              {t("settings.backupOptions.done", { path: result.path })}
            </p>
          ) : null}
          {result && !result.ok ? (
            <p className="field-error" role="alert">
              {t("settings.backupOptions.failed", {
                reason: errorText(result.error, t(`errors.${result.error.code}`)),
              })}
            </p>
          ) : null}
        </div>
      </div>
      <RestoreDefaults
        onClick={() => {
          setEveryText(String(DEFAULT_SETTINGS.backup.intervalMinutes));
          setKeepText(String(DEFAULT_SETTINGS.backup.keep));
          void updateSection("backup", { ...DEFAULT_SETTINGS.backup }).then(showFolder);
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
