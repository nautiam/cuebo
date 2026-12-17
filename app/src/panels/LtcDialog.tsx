import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import type { LtcChannelReport, LtcReport, Track } from "../backend/port";
import { Modal } from "../components/Modal";
import { useDocument } from "../document/store";
import type { LtcApply } from "../document/tracks";
import { useServices } from "../services";
import { formatTimecode, timecodeFromFrameNumber } from "../timecode/timecode";
import { useUi } from "./ui";

type Row = { status: "scanning" } | { status: "error" } | { status: "done"; report: LtcReport };

const MAX_SCANS = 2;

// Frames this far from Cuebo's own frame edges are worth a word.
const PHASE_LIMIT_SECONDS = 0.0005;

const fpsText = (fps: number) => String(Number(fps.toFixed(3)));
const minutes = (samples: number, sampleRate: number) => {
  const seconds = Math.floor(samples / sampleRate);
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
};

/** The channel a row is about: the first one that locked. */
const channelOf = (report: LtcReport): LtcChannelReport | undefined => report.found[0];

// On at first only when it is certain: one channel, a rate Cuebo offers, a steady timecode.
function ticked(report: LtcReport): boolean {
  const one = report.found.length === 1 ? report.found[0] : undefined;
  return one !== undefined && one.rate !== null && one.suggestion?.consistent === true;
}

function specOf(track: Track, report: LtcReport, takeOut: boolean): LtcApply | null {
  const one = channelOf(report);
  if (!one) return null;
  const known = one.rate !== null && one.suggestion !== null;
  const ltcChannels = takeOut ? report.found.map((found) => found.channel) : [];
  if (!known && !takeOut) return null;
  return {
    trackId: track.id,
    ...(known && one.rate && one.suggestion
      ? { rate: one.rate, offsetFrames: one.suggestion.offsetFrames }
      : {}),
    ltcChannels,
  };
}

export function LtcDialog() {
  const asked = useUi((state) => state.ltcDialog);
  // A new ask is a new dialog, so its tracks are read too.
  return asked ? <LtcForm key={asked.trackIds.join()} trackIds={asked.trackIds} /> : null;
}

function LtcForm({ trackIds }: { trackIds: string[] }) {
  const { t } = useTranslation();
  const { backend } = useServices();
  const doc = useDocument((state) => state.document);
  const [rows, setRows] = useState<Record<string, Row>>({});
  const [chosen, setChosen] = useState<Record<string, boolean>>({});
  const [takeOut, setTakeOut] = useState(true);

  // The paths are read once, when the dialog opens.
  // biome-ignore lint/correctness/useExhaustiveDependencies: one scan per opened dialog
  useEffect(() => {
    const stop = new AbortController();
    const tracks = useDocument.getState().document.tracks;
    const waiting = trackIds.flatMap((id) => {
      const path = tracks.find((track) => track.id === id)?.media.main?.absolutePath;
      return path ? [{ id, path }] : [];
    });
    for (const { id } of waiting) setRows((now) => ({ ...now, [id]: { status: "scanning" } }));
    const set = (id: string, row: Row) => {
      // A result that comes after the dialog is closed has nowhere to go.
      if (!stop.signal.aborted) setRows((now) => ({ ...now, [id]: row }));
    };
    const next = () => {
      const job = waiting.shift();
      if (!job || stop.signal.aborted) return;
      backend
        .scanLtc(job.path, stop.signal)
        .then(
          (report) => set(job.id, { status: "done", report }),
          () => set(job.id, { status: "error" }),
        )
        .finally(next);
    };
    // Each scan reads a whole file: a large drop must not read them all at once.
    for (let i = 0; i < MAX_SCANS; i += 1) next();
    return () => stop.abort();
  }, []);

  const shown = useMemo(
    () => trackIds.flatMap((id) => doc.tracks.filter((track) => track.id === id)),
    [trackIds, doc.tracks],
  );
  const close = () => useUi.setState({ ltcDialog: null });
  const isOn = (track: Track, row: Row | undefined) =>
    row?.status === "done" && channelOf(row.report) !== undefined
      ? (chosen[track.id] ?? ticked(row.report))
      : false;

  const specs: LtcApply[] = shown.flatMap((track) => {
    const row = rows[track.id];
    if (row?.status !== "done" || !isOn(track, row)) return [];
    const spec = specOf(track, row.report, takeOut);
    return spec ? [spec] : [];
  });

  const apply = () => {
    useDocument.getState().applyLtcFromFiles(specs);
    close();
  };

  return (
    <Modal
      title={t("ltc.title")}
      wide
      onCancel={close}
      actions={
        <>
          <button type="button" className="button" onClick={close}>
            {t("ltc.cancel")}
          </button>
          <button
            type="button"
            className="button button-primary"
            disabled={specs.length === 0}
            onClick={apply}
          >
            {t("ltc.apply")}
          </button>
        </>
      }
    >
      <ul className="ltc-rows">
        {shown.map((track) => {
          const row = rows[track.id];
          return (
            <li key={track.id}>
              <label>
                <input
                  type="checkbox"
                  aria-label={t("ltc.use", { name: track.name })}
                  checked={isOn(track, row)}
                  disabled={row?.status !== "done" || channelOf(row.report) === undefined}
                  onChange={(event) => setChosen({ ...chosen, [track.id]: event.target.checked })}
                />
                <strong>{track.name}</strong>
              </label>
              <RowText row={row} />
              {row?.status === "done" ? <Warnings report={row.report} takeOut={takeOut} /> : null}
            </li>
          );
        })}
      </ul>
      <label>
        <input
          type="checkbox"
          checked={takeOut}
          onChange={(event) => setTakeOut(event.target.checked)}
        />
        {t("ltc.takeOut")}
      </label>
    </Modal>
  );
}

function RowText({ row }: { row: Row | undefined }) {
  const { t } = useTranslation();
  if (!row || row.status === "scanning") return <p className="hint">{t("ltc.reading")}</p>;
  if (row.status === "error") return <p className="hint">{t("ltc.error")}</p>;
  const one = channelOf(row.report);
  if (!one) return <p className="hint">{t("ltc.none")}</p>;
  const fps = fpsText(one.measuredFps);
  const channel = one.channel + 1;
  return (
    <p className="hint">
      {one.rate && one.suggestion
        ? t("ltc.found", {
            channel,
            offset: formatTimecode(timecodeFromFrameNumber(one.suggestion.offsetFrames, one.rate)),
            fps,
          })
        : t("ltc.foundOther", { channel, fps })}
    </p>
  );
}

function Warnings({ report, takeOut }: { report: LtcReport; takeOut: boolean }) {
  const { t } = useTranslation();
  const one = channelOf(report);
  if (!one) return null;
  const notes: { text: string; info?: boolean }[] = [];
  const jump = one.suggestion?.jumps[0];
  if (jump !== undefined) {
    notes.push({ text: t("ltc.jump", { at: minutes(jump, report.sampleRate) }) });
  } else if (one.runs.length > 1 && one.suggestion?.consistent) {
    notes.push({ text: t("ltc.dropout"), info: true });
  }
  const phase = one.suggestion?.phaseSamples ?? 0;
  if (Math.abs(phase) > PHASE_LIMIT_SECONDS * report.sampleRate) {
    const ms = fpsText((Math.abs(phase) / report.sampleRate) * 1000);
    notes.push({ text: t("ltc.phase", { ms }) });
  }
  if (one.rate === null) {
    notes.push({ text: t("ltc.unsupported", { fps: fpsText(one.measuredFps) }) });
    if (!takeOut) notes.push({ text: t("ltc.nothingToApply"), info: true });
  }
  // The music is the first two channels; none is left when each of them is LTC.
  const music = Array.from({ length: Math.min(report.channels, 2) }, (_, i) => i);
  if (takeOut && music.every((channel) => report.found.some((f) => f.channel === channel))) {
    notes.push({ text: t("ltc.allLtc") });
  }
  return (
    <>
      {notes.map((note) => (
        <p key={note.text} className={note.info ? "hint" : "field-error"}>
          {note.text}
        </p>
      ))}
    </>
  );
}
