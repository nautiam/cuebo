import { type FormEvent, useState } from "react";
import { useTranslation } from "react-i18next";
import { Modal } from "../components/Modal";
import { selectedTrackBounds } from "../cues/bounds";
import { useCueSession } from "../cues/session";
import { cueByNumber, trackCues } from "../document/cueQueries";
import { useDocument } from "../document/store";
import { useServices } from "../services";
import { sampleAtFrame } from "../timecode/timecode";
import { useUi } from "./ui";

export function GoToCueDialog() {
  const open = useUi((state) => state.goToCueOpen);
  return open ? <GoToCueForm /> : null;
}

function GoToCueForm() {
  const { t } = useTranslation();
  const { transport } = useServices();
  const [number, setNumber] = useState("");
  const [missing, setMissing] = useState<string | null>(null);
  const close = () => useUi.setState({ goToCueOpen: false });

  const go = (event?: FormEvent) => {
    event?.preventDefault();
    const wanted = number.trim().replace(",", ".");
    const bounds = selectedTrackBounds();
    if (!wanted || !bounds) return;
    const { document, selectedTrackId, selectCues } = useDocument.getState();
    const cues = trackCues(document, selectedTrackId, useCueSession.getState().solo);
    const cue = cueByNumber(cues, wanted);
    if (!cue) {
      setMissing(number.trim());
      return;
    }
    const { sampleRate } = transport.getState();
    transport.seek(sampleAtFrame(cue.frame, sampleRate, bounds.track.frameRate));
    selectCues([cue.id], cue.id);
    close();
  };

  return (
    <Modal
      title={t("goToCue.title")}
      onCancel={close}
      actions={
        <>
          <button type="button" className="button" onClick={close}>
            {t("unsaved.cancel")}
          </button>
          <button type="submit" form="go-to-cue" className="button button-primary">
            {t("goToCue.go")}
          </button>
        </>
      }
    >
      <form id="go-to-cue" onSubmit={go}>
        <label className="field">
          {t("goToCue.number")}
          <input
            type="text"
            inputMode="decimal"
            value={number}
            data-autofocus
            aria-invalid={missing ? true : undefined}
            onChange={(event) => {
              setNumber(event.target.value);
              setMissing(null);
            }}
          />
          {missing ? (
            <span className="field-error" role="alert">
              {t("goToCue.missing", { number: missing })}
            </span>
          ) : null}
        </label>
      </form>
    </Modal>
  );
}
