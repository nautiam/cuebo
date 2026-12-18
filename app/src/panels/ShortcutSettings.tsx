import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { DEFAULT_SETTINGS, type NudgeUnit, type Settings } from "../backend/port";
import { updateSection, useSettings } from "../settings/store";
import {
  assignKey,
  captureKey,
  checkAssign,
  keyLabel,
  SLOTS,
  type Slot,
  slotKey,
} from "../shortcuts/bindings";
import { isMac } from "../shortcuts/platform";
import "./settings.css";

type Size = "small" | "medium" | "large";
const SIZES: Size[] = ["small", "medium", "large"];
const UNITS: NudgeUnit[] = ["frames", "seconds"];

const WHOLE = /^\d+$/;

// A whole number from 1 to 600, or null: the settings file holds the amount as an integer.
function amountOf(text: string): number | null {
  const trimmed = text.trim();
  if (!WHOLE.test(trimmed)) return null;
  const value = Number(trimmed);
  return value >= 1 && value <= 600 ? value : null;
}

// A combination as the keyboard names it here: Mod is Cmd on a Mac and Ctrl elsewhere.
function shown(combo: string): string {
  return keyLabel(combo.replace(/^Mod\+/, isMac() ? "Cmd+" : "Ctrl+").replace("+Mod+", "+Cmd+"));
}

type Note = { kind: "status" | "alert"; text: string };

export function ShortcutSettings() {
  const { t } = useTranslation();
  const shortcuts = useSettings((state) => state.settings.shortcuts);
  const [waiting, setWaiting] = useState<Slot | null>(null);
  const [note, setNote] = useState<Note | null>(null);
  const [amounts, setAmounts] = useState<Record<Size, string>>(() => ({
    small: String(shortcuts.nudge.small.amount),
    medium: String(shortcuts.nudge.medium.amount),
    large: String(shortcuts.nudge.large.amount),
  }));
  // The key that was just taken, whose release must not press the button again.
  const swallowed = useRef<string | null>(null);

  const slotName = (slot: Slot) =>
    slot.startsWith("dropCue")
      ? t("shortcuts.slots.dropCue", { n: slot.slice("dropCue".length) })
      : t(`shortcuts.slots.${slot}`);
  const save = (bindings: Settings["shortcuts"]["bindings"]) =>
    void updateSection("shortcuts", { bindings });

  const assign = (slot: Slot, captured: string | "remove") => {
    const current = useSettings.getState().settings.shortcuts.bindings;
    if (captured === "remove") {
      save(assignKey(current, slot, null));
      setNote({ kind: "status", text: t("shortcuts.noKeyNow", { slot: slotName(slot) }) });
      return;
    }
    const key = shown(captured);
    const check = checkAssign(current, slot, captured);
    if (!check.ok) {
      const text =
        check.reason === "fixed"
          ? t("shortcuts.fixedRefused", {
              key,
              slot: slotName(slot),
              combo: shown(check.combo),
              action: t(`shortcuts.fixed.${check.action}`),
            })
          : check.reason === "variant"
            ? t("shortcuts.variantRefused", {
                key,
                slot: slotName(slot),
                combo: shown(check.combo),
                other: slotName(check.other),
              })
            : t("shortcuts.moveKeysOnly", { slot: slotName(slot) });
      setNote({ kind: "alert", text });
      return;
    }
    save(assignKey(current, slot, captured));
    const lost = check.takenFrom.map((other) => t("shortcuts.noKeyNow", { slot: slotName(other) }));
    setNote({
      kind: "status",
      text: [t("shortcuts.nowKey", { slot: slotName(slot), key }), ...lost].join(" "),
    });
  };

  // While a slot waits, every key goes to it and to nothing else, Escape included.
  useEffect(() => {
    if (waiting === null) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        setWaiting(null);
        return;
      }
      const captured = captureKey(event, waiting);
      if (captured === null) return;
      event.preventDefault();
      event.stopPropagation();
      swallowed.current = event.key;
      assign(waiting, captured);
      setWaiting(null);
    };
    // WebKit on a Mac does not focus a button that is clicked, so no blur would end the wait.
    const onPointerDown = (event: PointerEvent) => {
      const target = event.target instanceof Element ? event.target : null;
      if (!target?.closest('[data-waiting="true"]')) setWaiting(null);
    };
    window.addEventListener("keydown", onKeyDown, true);
    window.addEventListener("pointerdown", onPointerDown, true);
    return () => {
      window.removeEventListener("keydown", onKeyDown, true);
      window.removeEventListener("pointerdown", onPointerDown, true);
    };
  });

  // Outlives the wait: the release comes after it has ended, and must not press the button.
  useEffect(() => {
    const onKeyUp = (event: KeyboardEvent) => {
      if (swallowed.current !== event.key) return;
      swallowed.current = null;
      event.preventDefault();
      event.stopPropagation();
    };
    window.addEventListener("keyup", onKeyUp, true);
    return () => window.removeEventListener("keyup", onKeyUp, true);
  }, []);

  const saveStep = (size: Size, text: string, unit?: NudgeUnit) => {
    const nudge = useSettings.getState().settings.shortcuts.nudge;
    const amount = amountOf(text) ?? nudge[size].amount;
    const next = { amount, unit: unit ?? nudge[size].unit };
    if (next.amount === nudge[size].amount && next.unit === nudge[size].unit) return;
    void updateSection("shortcuts", { nudge: { ...nudge, [size]: next } });
  };
  const leaveStep = (size: Size) => {
    if (amountOf(amounts[size]) === null) {
      setAmounts({ ...amounts, [size]: String(shortcuts.nudge[size].amount) });
    } else saveStep(size, amounts[size]);
  };

  return (
    <>
      <fieldset className="settings-choices">
        <legend>{t("shortcuts.steps.title")}</legend>
        <p className="settings-hint">{t("shortcuts.steps.hint")}</p>
        {SIZES.map((size) => {
          const invalid = amountOf(amounts[size]) === null;
          return (
            <div key={size} className="shortcut-step">
              <label className="field">
                {t(`shortcuts.steps.${size}`)}
                <input
                  type="text"
                  inputMode="numeric"
                  className="tabular"
                  value={amounts[size]}
                  aria-invalid={invalid}
                  onChange={(event) => setAmounts({ ...amounts, [size]: event.target.value })}
                  onBlur={() => leaveStep(size)}
                  onKeyDown={(event) => {
                    if (event.key !== "Enter") return;
                    event.preventDefault();
                    leaveStep(size);
                  }}
                />
              </label>
              <select
                aria-label={t("shortcuts.steps.unitOf", { step: t(`shortcuts.steps.${size}Of`) })}
                value={shortcuts.nudge[size].unit}
                onChange={(event) => saveStep(size, amounts[size], event.target.value as NudgeUnit)}
              >
                {UNITS.map((unit) => (
                  <option key={unit} value={unit}>
                    {t(`shortcuts.steps.${unit}`)}
                  </option>
                ))}
              </select>
              {invalid ? <span className="field-error">{t("shortcuts.steps.error")}</span> : null}
            </div>
          );
        })}
      </fieldset>

      <p className="settings-hint">{t("shortcuts.hint")}</p>
      <ul className="shortcut-list">
        {SLOTS.map((slot) => {
          const key = slotKey(shortcuts.bindings, slot);
          const text =
            waiting === slot
              ? t("shortcuts.press")
              : key === null
                ? t("shortcuts.none")
                : shown(key);
          return (
            <li key={slot}>
              <span className="shortcut-name">{slotName(slot)}</span>
              <button
                type="button"
                className="button shortcut-key"
                aria-label={`${slotName(slot)}: ${text}`}
                data-waiting={waiting === slot ? "true" : undefined}
                onClick={() => {
                  setNote(null);
                  setWaiting(slot);
                }}
                onBlur={() => setWaiting((now) => (now === slot ? null : now))}
              >
                {text}
              </button>
              <button
                type="button"
                className="icon-button"
                disabled={key === null}
                aria-label={t("shortcuts.remove", { slot: slotName(slot) })}
                title={t("shortcuts.remove", { slot: slotName(slot) })}
                onClick={() => {
                  save(assignKey(useSettings.getState().settings.shortcuts.bindings, slot, null));
                  setNote({
                    kind: "status",
                    text: t("shortcuts.noKeyNow", { slot: slotName(slot) }),
                  });
                }}
              >
                ×
              </button>
            </li>
          );
        })}
      </ul>
      {note ? (
        <p className={note.kind === "alert" ? "field-error" : "settings-path"} role={note.kind}>
          {note.text}
        </p>
      ) : null}
      <button
        type="button"
        className="button settings-restore"
        onClick={() => {
          const stock = structuredClone(DEFAULT_SETTINGS.shortcuts);
          setAmounts({
            small: String(stock.nudge.small.amount),
            medium: String(stock.nudge.medium.amount),
            large: String(stock.nudge.large.amount),
          });
          setWaiting(null);
          setNote(null);
          void updateSection("shortcuts", stock);
        }}
      >
        {t("settings.restore")}
      </button>
    </>
  );
}
