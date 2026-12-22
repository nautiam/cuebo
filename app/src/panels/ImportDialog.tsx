import type { TFunction } from "i18next";
import { type ReactNode, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  type Backend,
  type BackendError,
  type CueType,
  errorText,
  type Table,
  toError,
} from "../backend/port";
import { Modal } from "../components/Modal";
import { selectedTrackBounds } from "../cues/bounds";
import { useCueSession } from "../cues/session";
import { hiddenTypeIds, shownTypes } from "../document/cueQueries";
import { useDocument } from "../document/store";
import {
  type Ma2File,
  type Ma2Sequences,
  readGrandma2,
  readGrandma2Sequence,
} from "../exchange/grandma2Import";
import {
  MA3_MAPPING_COLUMNS,
  type Ma3File,
  type Ma3Track,
  ma3Rows,
  readGrandma3,
} from "../exchange/grandma3Import";
import {
  guessMapping,
  type ImportField,
  type ImportMapping,
  type ImportResult,
  type ImportTarget,
  mapRows,
} from "../exchange/importMap";
import { useSession } from "../project/session";
import { useServices } from "../services";
import "./import.css";
import { useUi } from "./ui";

const PREVIEW_ROWS = 8;
const GUESS_ROWS = 50;
const MAX_COLUMNS = 64;
const FIELDS: ImportField[] = ["time", "number", "type", "label", "fade", "note", "osc", "command"];

export function ImportDialog() {
  const open = useUi((state) => state.importOpen);
  return open ? <ImportFlow /> : null;
}

type Failure = BackendError | "empty" | "notMa" | "noMaEvents";

type Loaded =
  | { state: "reading" }
  | { state: "failed"; error: Failure }
  | { state: "ready"; table: Table }
  | { state: "ma3"; file: Ma3File }
  | { state: "ma2"; text: string; file: Ma2File };

async function load(backend: Backend, path: string): Promise<Loaded> {
  if (/\.xml$/i.test(path)) {
    const text = await backend.readText(path);
    const ma3 = readGrandma3(text);
    const ma2 = ma3 ? null : readGrandma2(text);
    const loaded: Loaded | null = ma3
      ? { state: "ma3", file: ma3 }
      : ma2
        ? { state: "ma2", text, file: ma2 }
        : null;
    if (!loaded) return { state: "failed", error: "notMa" };
    if (loaded.file.tracks.length === 0) return { state: "failed", error: "noMaEvents" };
    return loaded;
  }
  const table = await backend.readTable(path);
  return table.rows.length === 0 ? { state: "failed", error: "empty" } : { state: "ready", table };
}

function ImportFlow() {
  const { backend } = useServices();
  const [loaded, setLoaded] = useState<Loaded>({ state: "reading" });
  const started = useRef(false);

  useEffect(() => {
    if (started.current) return;
    started.current = true;
    const close = () => useUi.setState({ importOpen: false });
    (async () => {
      let path: string | null;
      try {
        path = await backend.pickTableToImport();
      } catch {
        path = null;
      }
      if (path === null) return close();
      try {
        setLoaded(await load(backend, path));
      } catch (reason) {
        setLoaded({ state: "failed", error: toError(reason) });
      }
    })();
  }, [backend]);

  if (loaded.state === "reading") return null;
  if (loaded.state === "failed") return <ImportFailed error={loaded.error} />;
  if (loaded.state === "ma3") return <Ma3Form file={loaded.file} />;
  if (loaded.state === "ma2") return <Ma2Form text={loaded.text} file={loaded.file} />;
  return <ImportForm table={loaded.table} />;
}

const close = () => useUi.setState({ importOpen: false });

const FAILURE_KEYS = {
  empty: "import.empty",
  notMa: "import.ma.notTimecode",
  noMaEvents: "import.ma.noEvents",
} as const;

// The shared notFound sentence is about audio files.
const readFailure = (error: BackendError, t: TFunction) =>
  errorText(error, error.code === "notFound" ? t("import.notFound") : t(`errors.${error.code}`));

function ImportFailed({ error }: { error: Failure }) {
  const { t } = useTranslation();
  return (
    <Modal
      title={t("import.title")}
      onCancel={close}
      actions={
        <button type="button" className="button" data-autofocus onClick={close}>
          {t("unsaved.cancel")}
        </button>
      }
    >
      <p className="field-error" role="alert">
        {typeof error === "string" ? t(FAILURE_KEYS[error]) : readFailure(error, t)}
      </p>
    </Modal>
  );
}

// The types a cue without a type of its own may take: ones the list would show and not locked.
function usableTypes(types: readonly CueType[], solo: readonly string[] | null): CueType[] {
  return types.filter((type) => !type.locked && (solo === null || solo.includes(type.id)));
}

function skipDetails(skipped: Partial<Record<string, number>>, t: TFunction) {
  return Object.entries(skipped)
    .filter(([, count = 0]) => count > 0)
    .map(([reason, count]) => t(`import.reasons.${reason}`, { count }))
    .join(", ");
}

// Taken once, when the dialog opens: the track and its cues as they were then.
function importSnapshot() {
  const store = useDocument.getState();
  const bounds = selectedTrackBounds();
  const solo = useCueSession.getState().solo;
  const target: ImportTarget | null = bounds
    ? {
        trackId: bounds.track.id,
        rate: bounds.track.frameRate,
        offsetFrames: bounds.track.offsetFrames,
        maxFrame: bounds.maxFrame,
        existing: store.document.cues.filter((cue) => cue.trackId === bounds.track.id),
        solo,
        hidden: hiddenTypeIds(store.document, bounds.track.id),
      }
    : null;
  return {
    target,
    types: store.document.cueTypes,
    usable: usableTypes(shownTypes(store.document, bounds?.track.id ?? null), solo),
  };
}

function finishImport(result: ImportResult, mapping: ImportMapping, details: string) {
  const ids = useDocument.getState().importCues(result, mapping);
  useDocument.getState().selectCues(ids, ids[0] ?? null);
  close();
  useSession.setState({
    notice: {
      kind: "info",
      key: details === "" ? "import.done" : "import.doneSkipped",
      values: { count: ids.length, details },
    },
  });
}

function ImportCount({ count, details }: { count: number; details: string }) {
  const { t } = useTranslation();
  return (
    <p className="import-count" role="status">
      {t("import.willImport", { count })}
      {details === "" ? "" : ` ${t("import.skipLine", { details })}`}
    </p>
  );
}

function TypeChoice({
  usable,
  value,
  onChange,
}: {
  usable: CueType[];
  value: string;
  onChange: (typeId: string) => void;
}) {
  const { t } = useTranslation();
  return (
    <label className="field">
      {t("import.defaultType")}
      <select value={value} onChange={(event) => onChange(event.target.value)}>
        {usable.map((type) => (
          <option key={type.id} value={type.id}>
            {type.name}
          </option>
        ))}
      </select>
    </label>
  );
}

function NoType() {
  const { t } = useTranslation();
  return (
    <p className="field-error" role="alert">
      {t("import.noType")}
    </p>
  );
}

function ImportActions({ count, onImport }: { count: number; onImport: () => void }) {
  const { t } = useTranslation();
  return (
    <>
      <button type="button" className="button" onClick={close}>
        {t("unsaved.cancel")}
      </button>
      <button
        type="button"
        className="button button-primary"
        disabled={count === 0}
        onClick={onImport}
      >
        {t("import.button")}
      </button>
    </>
  );
}

function TimecodeForm<T extends Ma3Track>({
  tracks,
  trackLabel,
  otherReason = "otherToken",
  notes,
}: {
  tracks: readonly T[];
  trackLabel: string;
  otherReason?: "otherToken" | "notGoto";
  notes: (track: T | undefined) => ReactNode;
}) {
  const { t } = useTranslation();
  const [{ target, types, usable }] = useState(importSnapshot);
  const [choice, setChoice] = useState(0);
  const [typeId, setTypeId] = useState(usable[0]?.id ?? "");
  const track = tracks[choice] ?? tracks[0];
  const mapping: ImportMapping = useMemo(
    () => ({ header: false, columns: MA3_MAPPING_COLUMNS, timeFormat: "timecode", typeId }),
    [typeId],
  );
  const result = useMemo(
    () =>
      target && track && usable.length > 0
        ? mapRows(ma3Rows(track, target.rate), mapping, target, types)
        : null,
    [target, track, mapping, types, usable.length],
  );
  const count = result?.cues.length ?? 0;
  const details =
    result && track
      ? skipDetails(
          {
            ...result.skipped,
            unreadable: result.skipped.unreadable + track.skipped.unreadable,
            [otherReason]: track.skipped.otherToken,
            noDestination: track.skipped.noDestination,
          },
          t,
        )
      : "";
  const run = () => {
    if (result && count > 0) finishImport(result, mapping, details);
  };

  return (
    <Modal
      title={t("import.title")}
      onCancel={close}
      actions={<ImportActions count={count} onImport={run} />}
    >
      {tracks.length > 1 ? (
        <label className="field">
          {trackLabel}
          <select value={choice} onChange={(event) => setChoice(Number(event.target.value))}>
            {tracks.map((one, index) => (
              <option key={one.position} value={index}>
                {one.name === "" ? t("import.ma3.trackN", { n: one.position }) : one.name}
              </option>
            ))}
          </select>
        </label>
      ) : null}
      {notes(track)}
      {usable.length > 0 ? (
        <div className="import-options">
          <TypeChoice usable={usable} value={typeId} onChange={setTypeId} />
        </div>
      ) : null}
      {usable.length === 0 ? <NoType /> : <ImportCount count={count} details={details} />}
    </Modal>
  );
}

function Ma3Form({ file }: { file: Ma3File }) {
  const { t } = useTranslation();
  return (
    <TimecodeForm
      tracks={file.tracks}
      trackLabel={t("import.ma3.track")}
      notes={(track) => (
        <>
          {file.oldVersion ? <p className="import-warning">{t("import.ma3.oldVersion")}</p> : null}
          {track && track.goPlus > 0 ? (
            <p className="import-warning">{t("import.ma3.goPlus", { count: track.goPlus })}</p>
          ) : null}
        </>
      )}
    />
  );
}

function Ma2Form({ text, file }: { text: string; file: Ma2File }) {
  const { t } = useTranslation();
  const { backend } = useServices();
  // By track position: a sequence file belongs to the track it was picked for.
  const [picked, setPicked] = useState<ReadonlyMap<number, Ma2Sequences>>(new Map());
  const [errors, setErrors] = useState<ReadonlyMap<number, string>>(new Map());
  const [picking, setPicking] = useState(false);
  const tracks = useMemo(
    () =>
      picked.size === 0 ? file.tracks : (readGrandma2(text, (at) => picked.get(at))?.tracks ?? []),
    [text, file, picked],
  );
  const pickSequence = async (position: number) => {
    const failed = (error: string | null) =>
      setErrors((before) => {
        const next = new Map(before);
        if (error === null) next.delete(position);
        else next.set(position, error);
        return next;
      });
    setPicking(true);
    try {
      const path = await backend.pickTableToImport();
      if (path === null) return;
      const read = readGrandma2Sequence(await backend.readText(path));
      failed(read ? null : t("import.ma2.notSequence"));
      if (read) setPicked((before) => new Map(before).set(position, read));
    } catch (reason) {
      const failure = toError(reason);
      failed(readFailure(failure, t));
    } finally {
      setPicking(false);
    }
  };
  return (
    <TimecodeForm
      tracks={tracks}
      trackLabel={t("import.ma2.track")}
      otherReason="notGoto"
      notes={(track) => {
        if (!track) return null;
        const chosen = picked.has(track.position);
        const error = errors.get(track.position);
        if (track.byIndex === 0 && !chosen) return null;
        return (
          <>
            {track.byIndex > 0 ? (
              <p className="import-warning">{t("import.ma2.byIndex", { count: track.byIndex })}</p>
            ) : null}
            {chosen && track.fromSequence === 0 ? (
              <p className="import-warning">{t("import.ma2.noMatch")}</p>
            ) : null}
            <button
              type="button"
              className="button"
              disabled={picking}
              onClick={() => void pickSequence(track.position)}
            >
              {t("import.ma2.pickSequence")}
            </button>
            {error ? (
              <p className="field-error" role="alert">
                {error}
              </p>
            ) : null}
          </>
        );
      }}
    />
  );
}

function ImportForm({ table }: { table: Table }) {
  const { t } = useTranslation();
  const [snapshot] = useState(importSnapshot);
  const { target, types, usable } = snapshot;
  // A very wide row would draw thousands of column choices; only the first columns are used.
  const [rows, tooWide] = useMemo(() => {
    const wide = table.rows.some((row) => row.length > MAX_COLUMNS);
    const kept = wide ? table.rows.map((row) => row.slice(0, MAX_COLUMNS)) : table.rows;
    return [kept, wide] as const;
  }, [table.rows]);
  const [mapping, setMapping] = useState<ImportMapping>(() =>
    guessMapping(rows, target?.rate ?? "30", usable[0]?.id ?? ""),
  );

  const result = useMemo(
    () => (target && usable.length > 0 ? mapRows(rows, mapping, target, types) : null),
    [rows, mapping, target, types, usable.length],
  );
  const count = result?.cues.length ?? 0;
  const details = result ? skipDetails(result.skipped, t) : "";

  const width = Math.max(0, ...rows.slice(0, GUESS_ROWS).map((row) => row.length));
  const preview = rows.slice(0, PREVIEW_ROWS);
  const fieldOf = (column: number) => FIELDS.find((field) => mapping.columns[field] === column);

  const assignColumn = (column: number, choice: string) => {
    const columns = { ...mapping.columns };
    for (const field of FIELDS) {
      if (columns[field] === column) delete columns[field];
    }
    if (choice !== "unused") columns[choice as ImportField] = column;
    setMapping({ ...mapping, columns });
  };

  const run = () => {
    if (result && count > 0) finishImport(result, mapping, details);
  };

  return (
    <Modal
      title={t("import.title")}
      wide
      onCancel={close}
      actions={<ImportActions count={count} onImport={run} />}
    >
      <label className="settings-check">
        <input
          type="checkbox"
          checked={mapping.header}
          onChange={(event) => setMapping({ ...mapping, header: event.target.checked })}
        />
        {t("import.header")}
      </label>

      {table.legacyEncoding ? <p className="import-warning">{t("import.legacyEncoding")}</p> : null}
      {tooWide ? (
        <p className="import-warning">{t("import.tooWide", { count: MAX_COLUMNS })}</p>
      ) : null}

      <div className="import-scroll">
        <table className="import-preview" aria-label={t("import.preview")}>
          <thead>
            <tr>
              {Array.from({ length: width }, (_, column) => (
                // biome-ignore lint/suspicious/noArrayIndexKey: columns have no identity but their place
                <th key={column}>
                  <select
                    aria-label={t("import.column", { n: column + 1 })}
                    value={fieldOf(column) ?? "unused"}
                    onChange={(event) => assignColumn(column, event.target.value)}
                  >
                    <option value="unused">{t("import.unused")}</option>
                    {FIELDS.map((field) => (
                      <option key={field} value={field}>
                        {t(`cueList.columns.${field}`)}
                      </option>
                    ))}
                  </select>
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {preview.map((row, index) => (
              // biome-ignore lint/suspicious/noArrayIndexKey: rows are shown in file order
              <tr key={index} data-header={mapping.header && index === 0 ? "true" : undefined}>
                {Array.from({ length: width }, (_, column) => (
                  // biome-ignore lint/suspicious/noArrayIndexKey: columns have no identity but their place
                  <td key={column} title={row[column]}>
                    {row[column]}
                  </td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
      </div>

      <div className="import-options">
        <label className="field">
          {t("import.timeFormat")}
          <select
            value={mapping.timeFormat}
            onChange={(event) =>
              setMapping({
                ...mapping,
                timeFormat: event.target.value as ImportMapping["timeFormat"],
              })
            }
          >
            <option value="timecode">{t("import.timecode")}</option>
            <option value="seconds">{t("import.seconds")}</option>
          </select>
        </label>
        {usable.length > 0 ? (
          <TypeChoice
            usable={usable}
            value={mapping.typeId}
            onChange={(typeId) => setMapping({ ...mapping, typeId })}
          />
        ) : null}
      </div>

      {usable.length === 0 ? <NoType /> : <ImportCount count={count} details={details} />}
    </Modal>
  );
}
