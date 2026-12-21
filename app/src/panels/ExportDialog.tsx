import { useState } from "react";
import { useTranslation } from "react-i18next";
import { type BackendError, errorText, fileNameOf, joinPath, toError } from "../backend/port";
import { Modal } from "../components/Modal";
import { useCueSession } from "../cues/session";
import { isShown, shownOnAny } from "../document/cueQueries";
import type { ProjectDocument } from "../document/model";
import { useDocument } from "../document/store";
import { type ExportOptions, exportFiles } from "../exchange/exportRows";
import { useSession } from "../project/session";
import { useServices } from "../services";
import "./import.css";
import { useUi } from "./ui";

type File = ReturnType<typeof exportFiles>[number];

const close = () => useUi.setState({ exportOpen: false });
const cuesIn = (files: readonly File[]) =>
  files.reduce((sum, file) => sum + (file.table ? file.table.rows.length - 1 : file.cues), 0);

export function ExportDialog() {
  const open = useUi((state) => state.exportOpen);
  return open ? <ExportForm /> : null;
}

interface Clash {
  folder: string;
  written: File[];
  clash: File[];
  /** Set when the one file of the export is what is already there. */
  single?: { path: string; file: File };
}

// What the system's save dialog may leave off: it confirms the name as it was typed.
const ENDINGS = {
  csv: [".csv"],
  tab: [".tsv", ".tab", ".txt"],
  reaper: [".csv"],
  chamsys: [".csv"],
  grandma3: [".xml"],
} as const;
const ADDED = {
  csv: ".csv",
  tab: ".tsv",
  reaper: ".csv",
  chamsys: ".csv",
  grandma3: ".xml",
} as const;

function finishedFile(file: File, path: string) {
  close();
  useSession.setState({
    notice: {
      kind: "info",
      key: "export.doneFile",
      values: { count: cuesIn([file]), name: fileNameOf(path) },
    },
  });
}

// With no track chosen a type is shown as the project has it.
function shownOnChosen(doc: ProjectDocument, trackIds: readonly string[], typeId: string) {
  return trackIds.length === 0 ? isShown(doc, null, typeId) : shownOnAny(doc, trackIds, typeId);
}

/** The folder of the project file, ending in its separator; without one the system picks. */
function projectFolder(): string | undefined {
  const path = useSession.getState().path;
  return path ? path.slice(0, path.length - fileNameOf(path).length) : undefined;
}

function ExportForm() {
  const { t } = useTranslation();
  const { backend } = useServices();
  const doc = useDocument((state) => state.document);
  const path = useSession((state) => state.path);
  // Every track starts chosen: a type starts chosen when one of them shows it.
  const [typeIds, setTypeIds] = useState<Set<string>>(() => {
    const solo = useCueSession.getState().solo;
    const { document } = useDocument.getState();
    const all = document.tracks.map((track) => track.id);
    return new Set(
      document.cueTypes
        .filter((type) => shownOnChosen(document, all, type.id))
        .filter((type) => solo === null || solo.includes(type.id))
        .map((type) => type.id),
    );
  });
  const [trackIds, setTrackIds] = useState<Set<string>>(
    () => new Set(useDocument.getState().document.tracks.map((track) => track.id)),
  );
  const [format, setFormat] = useState<ExportOptions["format"]>("csv");
  const [perTrackTicked, setPerTrack] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [asking, setAsking] = useState<Clash | null>(null);

  const perTrack = perTrackTicked || format === "grandma3";
  const projectName = path
    ? backend.fileName(path).replace(/\.cuebo$/i, "")
    : t("project.untitled");
  const options: ExportOptions = {
    format,
    trackIds: [...trackIds],
    typeIds: [...typeIds],
    perTrack,
  };
  const files = exportFiles(doc, options, projectName);
  const fileCount = (count: number) => t("export.files", { count });

  const toggle = (set: Set<string>, id: string, on: boolean) => {
    const next = new Set(set);
    if (on) next.add(id);
    else next.delete(id);
    return next;
  };

  const reason = (failure: BackendError) => errorText(failure, t(`errors.${failure.code}`));
  const fail = (name: string, failure: BackendError, written: number) => {
    const before = written > 0 ? ` ${t("export.writtenBefore", { count: written })}` : "";
    setError(`${t("export.failed", { name, reason: reason(failure) })}${before}`);
  };

  const finish = (written: File[], folder: string, kept: number) => {
    close();
    const keptText = kept > 0 ? t("export.kept", { count: kept }) : "";
    const notice =
      written.length === 0
        ? { key: "export.nothingWritten", values: { kept: keptText } }
        : {
            key: kept > 0 ? "export.doneFolderKept" : "export.doneFolder",
            values: {
              count: cuesIn(written),
              files: fileCount(written.length),
              folder,
              kept: keptText,
            },
          };
    useSession.setState({ notice: { kind: "info", ...notice } });
  };

  // Reaper and MagicQ read their files as they are written; a byte-order mark could spoil the
  // first cell.
  const tableOptions: [] | [{ bom: boolean }] =
    format === "reaper" || format === "chamsys" ? [{ bom: false }] : [];
  const write = (path: string, file: File, mode: "create" | "replace") =>
    file.text !== undefined
      ? backend.writeText(path, file.text, mode)
      : backend.writeTable(path, file.table, mode, ...tableOptions);

  const toFile = async (file: File) => {
    let chosen: string | null;
    try {
      const folder = projectFolder();
      const suggested = folder ? `${folder}${file.fileName}` : file.fileName;
      chosen = await backend.pickTableSavePath(suggested, format === "tab" ? "tab" : "csv");
    } catch (reasonGiven) {
      setError(t("export.pickFailed", { reason: reason(toError(reasonGiven)) }));
      return;
    }
    if (chosen === null) return;
    const lower = chosen.toLowerCase();
    const named = ENDINGS[format].some((ending) => lower.endsWith(ending));
    const path = named ? chosen : `${chosen}${ADDED[format]}`;
    try {
      // The system dialog asked about the name as typed, so a name given an ending is checked here.
      await write(path, file, named ? "replace" : "create");
    } catch (reasonGiven) {
      const failure = toError(reasonGiven);
      if (!named && failure.code === "exists") {
        const there = { ...file, fileName: fileNameOf(path) };
        setAsking({ folder: "", written: [], clash: [there], single: { path, file } });
        return;
      }
      fail(fileNameOf(path), failure, 0);
      return;
    }
    finishedFile(file, path);
  };

  // Writes `list` into `folder`; returns the files that were there already when `mode` is "create".
  const writeAll = async (
    list: File[],
    folder: string,
    mode: "create" | "replace",
    written: File[],
  ): Promise<File[] | null> => {
    const clash: File[] = [];
    for (const file of list) {
      try {
        await write(joinPath(folder, file.fileName), file, mode);
        written.push(file);
      } catch (reasonGiven) {
        const failure = toError(reasonGiven);
        if (mode === "create" && failure.code === "exists") clash.push(file);
        else {
          fail(file.fileName, failure, written.length);
          return null;
        }
      }
    }
    return clash;
  };

  const toFolder = async (list: File[]) => {
    let folder: string | null;
    try {
      folder = await backend.pickFolder(projectFolder());
    } catch (reasonGiven) {
      setError(t("export.pickFailed", { reason: reason(toError(reasonGiven)) }));
      return;
    }
    if (folder === null) return;
    const written: File[] = [];
    const clash = await writeAll(list, folder, "create", written);
    if (clash === null) return;
    if (clash.length > 0) setAsking({ folder, written, clash });
    else finish(written, folder, 0);
  };

  const run = async () => {
    if (files.length === 0 || busy) return;
    setBusy(true);
    setError(null);
    try {
      if (perTrack) await toFolder(files);
      else await toFile(files[0] as File);
    } finally {
      setBusy(false);
    }
  };

  const replace = async (answer: Clash) => {
    setAsking(null);
    setBusy(true);
    try {
      if (answer.single) {
        try {
          await write(answer.single.path, answer.single.file, "replace");
        } catch (reasonGiven) {
          fail(fileNameOf(answer.single.path), toError(reasonGiven), 0);
          return;
        }
        finishedFile(answer.single.file, answer.single.path);
        return;
      }
      const written = [...answer.written];
      const again = await writeAll(answer.clash, answer.folder, "replace", written);
      if (again !== null) finish(written, answer.folder, 0);
    } finally {
      setBusy(false);
    }
  };

  // For one file, keeping it means back to the dialog; for a folder, the rest is already written.
  const keep = (answer: Clash) => {
    if (answer.single) setAsking(null);
    else finish(answer.written, answer.folder, answer.clash.length);
  };

  if (asking) {
    return (
      <Modal
        key="replace"
        title={t("export.replaceTitle", { count: asking.clash.length })}
        onCancel={() => keep(asking)}
        actions={
          <>
            <button type="button" className="button" onClick={() => keep(asking)}>
              {asking.single ? t("export.keepOne") : t("export.keep")}
            </button>
            <button
              type="button"
              className="button button-primary"
              data-autofocus
              onClick={() => void replace(asking)}
            >
              {t("export.replace")}
            </button>
          </>
        }
      >
        <p className="modal-body">{t("export.replaceBody")}</p>
        <ul className="export-names">
          {asking.clash.map((file) => (
            <li key={file.fileName}>{file.fileName}</li>
          ))}
        </ul>
      </Modal>
    );
  }

  return (
    <Modal
      key="export"
      title={t("export.title")}
      onCancel={() => {
        if (!busy) close();
      }}
      actions={
        <>
          <button type="button" className="button" disabled={busy} onClick={close}>
            {t("unsaved.cancel")}
          </button>
          <button
            type="button"
            className="button button-primary"
            disabled={files.length === 0 || busy}
            onClick={() => void run()}
          >
            {t("export.button")}
          </button>
        </>
      }
    >
      <div className="export-sections">
        <fieldset className="settings-choices">
          <legend>{t("export.types")}</legend>
          {doc.cueTypes.map((type) => (
            <label key={type.id}>
              <input
                type="checkbox"
                checked={typeIds.has(type.id)}
                onChange={(event) => setTypeIds(toggle(typeIds, type.id, event.target.checked))}
              />
              {shownOnChosen(doc, [...trackIds], type.id)
                ? type.name
                : t("export.hiddenType", { name: type.name })}
            </label>
          ))}
        </fieldset>
        <fieldset className="settings-choices">
          <legend>{t("export.tracks")}</legend>
          {doc.tracks.map((track) => (
            <label key={track.id}>
              <input
                type="checkbox"
                checked={trackIds.has(track.id)}
                onChange={(event) => setTrackIds(toggle(trackIds, track.id, event.target.checked))}
              />
              {track.name}
            </label>
          ))}
          <button
            type="button"
            className="button"
            onClick={() => setTrackIds(new Set(doc.tracks.map((track) => track.id)))}
          >
            {t("export.selectAll")}
          </button>
        </fieldset>
        <fieldset className="settings-choices">
          <legend>{t("export.format")}</legend>
          {(["csv", "tab", "reaper", "chamsys", "grandma3"] as const).map((choice) => (
            <label key={choice}>
              <input
                type="radio"
                name="export-format"
                checked={format === choice}
                onChange={() => setFormat(choice)}
              />
              {choice === "csv" || choice === "tab"
                ? t(`export.formats.${choice}`)
                : t(`export.${choice}.format`)}
            </label>
          ))}
          {format !== "csv" && format !== "tab" ? (
            <p className="modal-body">{t(`export.${format}.hint`)}</p>
          ) : null}
          <label>
            <input
              type="checkbox"
              checked={perTrack}
              disabled={format === "grandma3"}
              onChange={(event) => setPerTrack(event.target.checked)}
            />
            {t("export.perTrack")}
          </label>
        </fieldset>
      </div>
      <p className="import-count" role="status">
        {t("export.willWrite", { count: cuesIn(files), files: fileCount(files.length) })}
      </p>
      {error ? (
        <p className="field-error" role="alert">
          {error}
        </p>
      ) : null}
    </Modal>
  );
}
