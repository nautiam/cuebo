import {
  type FocusEvent,
  type KeyboardEvent,
  type MouseEvent,
  type Ref,
  useImperativeHandle,
  useLayoutEffect,
  useRef,
} from "react";
import { useTranslation } from "react-i18next";
import type { Cue } from "../backend/port";
import { commitCell } from "../cues/cells";
import { beginEdit, endEdit, useCueSession } from "../cues/session";
import { useServices } from "../services";
import { modKey } from "../shortcuts/platform";
import { useShowMode } from "../show/showMode";

type Field = "label" | "note";
type TextField = HTMLInputElement | HTMLTextAreaElement;

/** The label and the whole note of the one selected cue, the note on as many lines as it has. */
export function CueDetails({
  cue,
  locked,
  noteRef,
  onDone,
  onClickCapture,
}: {
  cue: Cue;
  locked: boolean;
  noteRef: Ref<HTMLTextAreaElement | null>;
  /** Puts the keyboard back on the cue's cell for `field` in the list. */
  onDone(field: Field): void;
  /** Sees each press and click on the box first, mouse down included. */
  onClickCapture(event: MouseEvent): void;
}) {
  const { t } = useTranslation();
  const readOnly = useShowMode((state) => state.on) || locked;
  // Keyed by the value, so an undo or an edit in the table shows here.
  return (
    <fieldset
      className="cue-details"
      aria-label={t("cueList.details")}
      onMouseDownCapture={onClickCapture}
      onClickCapture={onClickCapture}
    >
      <DetailField
        key={`label:${cue.id}:${cue.label}`}
        cue={cue}
        field="label"
        name={t("cueList.columns.label")}
        readOnly={readOnly}
        onDone={onDone}
      />
      <DetailField
        key={`note:${cue.id}:${cue.note}`}
        cue={cue}
        field="note"
        name={t("cueList.columns.note")}
        readOnly={readOnly}
        onDone={onDone}
        fieldRef={noteRef}
      />
    </fieldset>
  );
}

function DetailField(props: {
  cue: Cue;
  field: Field;
  name: string;
  readOnly: boolean;
  onDone(field: Field): void;
  fieldRef?: Ref<HTMLTextAreaElement | null>;
}) {
  const { cue, field, readOnly } = props;
  const { transport } = useServices();
  const element = useRef<(HTMLInputElement & HTMLTextAreaElement) | null>(null);
  useImperativeHandle(props.fieldRef, () => element.current as HTMLTextAreaElement, []);
  // The text as the field first read it: a text area turns CR LF into LF, an input drops breaks.
  const shown = useRef("");
  const draft = useRef<string | null>(null);
  const finish = (close = true) => {
    const text = draft.current;
    draft.current = null;
    if (!readOnly && text !== null && text !== shown.current) commitCell(cue.id, field, text);
    const { editing } = useCueSession.getState();
    const mine = editing?.box && editing.cueId === cue.id && editing.cell === field;
    if (close && mine) endEdit({ transport });
  };
  const latest = useRef(finish);
  latest.current = finish;

  useLayoutEffect(() => {
    shown.current = element.current?.value ?? "";
    // Another cue selected, or the box gone, without a blur first: what was typed is kept.
    // Still in the page here, so a field that has already handed the keyboard on (Tab to the
    // other field redraws this one in between) does not end the typing and restart playback.
    return () => latest.current(element.current === document.activeElement);
  }, []);

  const onKeyDown = (event: KeyboardEvent<TextField>) => {
    if (event.nativeEvent.isComposing) return;
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      draft.current = null;
      event.currentTarget.value = shown.current;
    } else if (!(event.key === "Enter" && (field === "label" || modKey(event)))) {
      return;
    }
    event.preventDefault();
    finish();
    props.onDone(field);
  };

  const common = {
    ref: element,
    defaultValue: cue[field],
    readOnly,
    className: "cue-details-input",
    onFocus: () => {
      if (!readOnly) beginEdit(cue.id, field, { transport }, true);
    },
    onChange: (event: { target: { value: string } }) => {
      draft.current = event.target.value;
    },
    onBlur: (event: FocusEvent) => {
      // The whole window lost focus: what was typed waits for it to come back.
      if (!document.hasFocus()) return;
      // On to the other field: playback stays paused rather than starting for a moment.
      const next = event.relatedTarget instanceof Element ? event.relatedTarget : null;
      finish(!next?.closest(".cue-details"));
    },
    onKeyDown,
  };
  return field === "note" ? (
    <label className="cue-details-field">
      <span>{props.name}</span>
      <textarea rows={3} {...common} />
    </label>
  ) : (
    <label className="cue-details-field">
      <span>{props.name}</span>
      <input type="text" {...common} />
    </label>
  );
}
