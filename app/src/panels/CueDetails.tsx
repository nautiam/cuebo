import type { FocusEvent, KeyboardEvent, Ref } from "react";
import { useTranslation } from "react-i18next";
import type { Cue } from "../backend/port";
import { commitCell } from "../cues/cells";
import { modKey } from "../shortcuts/platform";
import { useShowMode } from "../show/showMode";

type Field = "label" | "note";
type TextField = HTMLInputElement | HTMLTextAreaElement;

/** The label and the whole note of the one selected cue, the note on as many lines as it has. */
export function CueDetails({
  cue,
  locked,
  noteRef,
}: {
  cue: Cue;
  locked: boolean;
  noteRef: Ref<HTMLTextAreaElement>;
}) {
  const { t } = useTranslation();
  const readOnly = useShowMode((state) => state.on) || locked;

  const props = (field: Field) => ({
    defaultValue: cue[field],
    readOnly,
    className: "cue-details-input",
    onBlur: (event: FocusEvent<TextField>) => {
      // The whole window lost focus: what was typed waits for it to come back.
      if (readOnly || !document.hasFocus()) return;
      if (event.currentTarget.value !== cue[field]) {
        commitCell(cue.id, field, event.currentTarget.value);
      }
    },
    onKeyDown: (event: KeyboardEvent<TextField>) => {
      if (event.nativeEvent.isComposing) return;
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        event.currentTarget.value = cue[field];
        event.currentTarget.blur();
      } else if (event.key === "Enter" && (field === "label" || modKey(event))) {
        event.preventDefault();
        event.currentTarget.blur();
      }
    },
  });

  // Keyed by the value, so an undo or an edit in the table shows here.
  return (
    <fieldset className="cue-details" aria-label={t("cueList.details")}>
      <label className="cue-details-field">
        <span>{t("cueList.columns.label")}</span>
        <input key={`${cue.id}:${cue.label}`} type="text" {...props("label")} />
      </label>
      <label className="cue-details-field">
        <span>{t("cueList.columns.note")}</span>
        <textarea key={`${cue.id}:${cue.note}`} ref={noteRef} rows={3} {...props("note")} />
      </label>
    </fieldset>
  );
}
