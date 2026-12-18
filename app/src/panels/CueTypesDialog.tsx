import { ChevronDown, ChevronUp, Trash2 } from "lucide-react";
import { type FormEvent, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Modal } from "../components/Modal";
import { isShown } from "../document/cueQueries";
import { checkCueTypeName, type NameProblem } from "../document/cueTypes";
import type { CueType } from "../document/model";
import { useDocument } from "../document/store";
import { cellProblem } from "../osc/describe";
import { fitsCell } from "../osc/syntax";
import "./cues.css";
import { useUi } from "./ui";

const store = useDocument.getState;
const close = () => useUi.setState({ cueTypesOpen: false, cueTypesStartNew: false });

export function CueTypesDialog() {
  const open = useUi((state) => state.cueTypesOpen);
  return open ? <CueTypesForm /> : null;
}

function CueTypesForm() {
  const { t } = useTranslation();
  const types = useDocument((state) => state.document.cueTypes);
  const cues = useDocument((state) => state.document.cues);
  const startNew = useUi((state) => state.cueTypesStartNew);
  const [deleting, setDeleting] = useState<string | null>(null);
  const counts = useMemo(() => {
    const byType = new Map<string, number>();
    for (const cue of cues) byType.set(cue.typeId, (byType.get(cue.typeId) ?? 0) + 1);
    return byType;
  }, [cues]);
  const doomed = types.find((type) => type.id === deleting);

  const remove = (type: CueType) => {
    if ((counts.get(type.id) ?? 0) === 0) useDocument.getState().removeCueType(type.id);
    else setDeleting(type.id);
  };

  return (
    <>
      <Modal
        title={t("cueTypes.title")}
        onCancel={close}
        wide
        actions={
          <button type="button" className="button button-primary" onClick={close}>
            {t("cueTypes.done")}
          </button>
        }
      >
        <ul className="cue-type-list">
          {types.map((type, index) => (
            <TypeRow
              key={type.id}
              type={type}
              first={index === 0}
              last={index === types.length - 1}
              index={index}
              autoFocus={!startNew && index === 0}
              onDelete={() => remove(type)}
            />
          ))}
        </ul>
        <NewType autoFocus={startNew} />
      </Modal>
      {doomed ? (
        <Modal
          title={t("cueTypes.deleteConfirm", {
            name: doomed.name,
            count: counts.get(doomed.id) ?? 0,
          })}
          onCancel={() => setDeleting(null)}
          actions={
            <>
              <button type="button" className="button" onClick={() => setDeleting(null)}>
                {t("cueTypes.cancel")}
              </button>
              <button
                type="button"
                className="button button-danger"
                data-autofocus
                onClick={() => {
                  useDocument.getState().removeCueType(doomed.id);
                  setDeleting(null);
                }}
              >
                {t("cueTypes.delete")}
              </button>
            </>
          }
        />
      ) : null}
    </>
  );
}

function NameError({ problem }: { problem: NameProblem | null }) {
  const { t } = useTranslation();
  if (!problem) return null;
  return (
    <p className="field-error cue-type-error" role="alert">
      {t(`cueTypes.nameErrors.${problem}`)}
    </p>
  );
}

interface TypeRowProps {
  type: CueType;
  index: number;
  first: boolean;
  last: boolean;
  autoFocus: boolean;
  onDelete: () => void;
}

function TypeRow({ type, index, first, last, autoFocus, onDelete }: TypeRowProps) {
  const { t } = useTranslation();
  const [text, setText] = useState(type.name);
  const [problem, setProblem] = useState<NameProblem | null>(null);
  const colour = useRef<HTMLInputElement>(null);
  const trackId = useDocument((state) => state.selectedTrackId);
  const shown = useDocument((state) => isShown(state.document, trackId, type.id));
  // Per track, the box shows and sets the selected track; with none there is nothing to set.
  const noTrack = useDocument(
    (state) => state.document.cueTypeVisibility === "perTrack" && trackId === null,
  );

  useEffect(() => {
    setText(type.name);
    setProblem(null);
  }, [type.name]);

  // The native "change" fires once a colour is picked; React's onChange fires on every step.
  useEffect(() => {
    const input = colour.current;
    if (!input) return;
    const onPick = () => {
      if (input.value.toLowerCase() !== type.color.toLowerCase()) {
        store().setCueTypeColor(type.id, input.value.toUpperCase());
      }
    };
    input.addEventListener("change", onPick);
    return () => input.removeEventListener("change", onPick);
  }, [type.id, type.color]);

  const commit = () => {
    if (text.trim() === type.name) {
      setText(type.name);
      setProblem(null);
      return;
    }
    const found = checkCueTypeName(store().document, text, type.id);
    setProblem(found);
    if (!found) store().renameCueType(type.id, text);
  };

  return (
    <li className="cue-type-row" data-hidden={shown ? undefined : "true"}>
      <input
        ref={colour}
        key={type.color}
        type="color"
        className="cue-type-colour"
        defaultValue={type.color.toLowerCase()}
        aria-label={t("cueTypes.colourOf", { name: type.name })}
      />
      <input
        type="text"
        className="cue-type-name"
        value={text}
        data-autofocus={autoFocus ? true : undefined}
        aria-label={t("cueTypes.nameOf", { name: type.name })}
        aria-invalid={problem ? true : undefined}
        onChange={(event) => setText(event.target.value)}
        onBlur={commit}
        onKeyDown={(event) => {
          if (event.key !== "Enter") return;
          // Enter keeps the field's own meaning: it does not press the dialog's button.
          event.preventDefault();
          commit();
        }}
      />
      <label className="cue-type-toggle">
        <input
          type="checkbox"
          checked={shown}
          disabled={noTrack}
          onChange={(event) => store().setCueTypeShown(trackId, type.id, event.target.checked)}
        />
        {t("cueTypes.shown")}
      </label>
      <label className="cue-type-toggle">
        <input
          type="checkbox"
          checked={type.locked}
          onChange={(event) => store().setCueTypeLocked(type.id, event.target.checked)}
        />
        {t("cueTypes.locked")}
      </label>
      <span className="cue-type-actions">
        <button
          type="button"
          className="icon-button"
          disabled={first}
          aria-label={t("cueTypes.moveUp", { name: type.name })}
          onClick={() => store().moveCueType(type.id, index - 1)}
        >
          <ChevronUp size={16} aria-hidden />
        </button>
        <button
          type="button"
          className="icon-button"
          disabled={last}
          aria-label={t("cueTypes.moveDown", { name: type.name })}
          onClick={() => store().moveCueType(type.id, index + 1)}
        >
          <ChevronDown size={16} aria-hidden />
        </button>
        <button
          type="button"
          className="icon-button cue-type-delete"
          aria-disabled={type.locked ? "true" : undefined}
          aria-label={t(type.locked ? "cueTypes.unlockToDelete" : "cueTypes.deleteType", {
            name: type.name,
          })}
          title={type.locked ? t("cueTypes.unlockToDelete", { name: type.name }) : undefined}
          onClick={type.locked ? undefined : onDelete}
        >
          <Trash2 size={15} aria-hidden />
        </button>
      </span>
      <OscDefault type={type} />
      <NameError problem={problem} />
    </li>
  );
}

// The message the cues of a type send when their own is empty; read as a cue's is.
function OscDefault({ type }: { type: CueType }) {
  const { t } = useTranslation();
  const [text, setText] = useState(type.osc);
  const [tooLong, setTooLong] = useState(false);
  useEffect(() => {
    setText(type.osc);
    setTooLong(false);
  }, [type.osc]);
  const commit = () => {
    const kept = text.trim();
    if (kept === type.osc) {
      setText(type.osc);
      return;
    }
    setTooLong(!fitsCell(kept));
    if (fitsCell(kept)) store().setCueTypeOsc(type.id, kept);
  };
  const problem = tooLong ? t("cueList.problems.tooLong") : cellProblem(t, text);
  return (
    <div className="cue-type-osc">
      <input
        type="text"
        value={text}
        placeholder={t("cueTypes.defaultOsc")}
        aria-label={t("cueTypes.oscOf", { name: type.name })}
        aria-invalid={problem ? true : undefined}
        onChange={(event) => setText(event.target.value)}
        onBlur={commit}
        onKeyDown={(event) => {
          if (event.key !== "Enter") return;
          event.preventDefault();
          commit();
        }}
      />
      {problem ? (
        <p className="field-error" role={tooLong ? "alert" : undefined}>
          {problem}
        </p>
      ) : null}
    </div>
  );
}

function NewType({ autoFocus }: { autoFocus: boolean }) {
  const { t } = useTranslation();
  const [text, setText] = useState("");
  const [problem, setProblem] = useState<NameProblem | null>(null);

  const submit = (event: FormEvent) => {
    event.preventDefault();
    const found = checkCueTypeName(useDocument.getState().document, text);
    setProblem(found);
    if (found) return;
    useDocument.getState().addCueType(text);
    setText("");
  };

  return (
    <form className="cue-type-new" onSubmit={submit}>
      <input
        type="text"
        value={text}
        placeholder={t("cueTypes.newPlaceholder")}
        data-autofocus={autoFocus ? true : undefined}
        aria-label={t("cueTypes.newName")}
        aria-invalid={problem ? true : undefined}
        onChange={(event) => setText(event.target.value)}
      />
      <button type="submit" className="button">
        {t("cueTypes.add")}
      </button>
      <NameError problem={problem} />
    </form>
  );
}
