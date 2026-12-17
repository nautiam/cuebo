import type { TFunction } from "i18next";
import { useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { type BackendError, type CueType, errorText, type Table } from "../backend/port";
import { Modal } from "../components/Modal";
import { selectedTrackBounds } from "../cues/bounds";
import { useCueSession } from "../cues/session";
import { hiddenTypeIds, shownTypes } from "../document/cueQueries";
import { useDocument } from "../document/store";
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

function asError(reason: unknown): BackendError {
  if (typeof reason === "object" && reason !== null && "code" in reason) {
    return reason as BackendError;
  }
  return { code: "io", message: String(reason) };
}

export function ImportDialog() {
  const open = useUi((state) => state.importOpen);
  return open ? <ImportFlow /> : null;
}

type Loaded =
  | { state: "reading" }
  | { state: "failed"; error: BackendError | "empty" }
  | { state: "ready"; table: Table };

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
        const table = await backend.readTable(path);
        setLoaded(
          table.rows.length === 0 ? { state: "failed", error: "empty" } : { state: "ready", table },
        );
      } catch (reason) {
        setLoaded({ state: "failed", error: asError(reason) });
      }
    })();
  }, [backend]);

  if (loaded.state === "reading") return null;
  if (loaded.state === "failed") return <ImportFailed error={loaded.error} />;
  return <ImportForm table={loaded.table} />;
}

const close = () => useUi.setState({ importOpen: false });

function ImportFailed({ error }: { error: BackendError | "empty" }) {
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
        {error === "empty" ? t("import.empty") : errorText(error, t(`errors.${error.code}`))}
      </p>
    </Modal>
  );
}

// The types a cue without a type of its own may take: ones the list would show and not locked.
function usableTypes(types: readonly CueType[], solo: readonly string[] | null): CueType[] {
  return types.filter((type) => !type.locked && (solo === null || solo.includes(type.id)));
}

function skipDetails(skipped: ImportResult["skipped"], t: TFunction) {
  return (Object.keys(skipped) as (keyof ImportResult["skipped"])[])
    .filter((reason) => skipped[reason] > 0)
    .map((reason) => t(`import.reasons.${reason}`, { count: skipped[reason] }))
    .join(", ");
}

function ImportForm({ table }: { table: Table }) {
  const { t } = useTranslation();
  const [snapshot] = useState(() => {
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
  });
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
    if (!result || count === 0) return;
    const store = useDocument.getState();
    const ids = store.importCues(result, mapping);
    useDocument.getState().selectCues(ids, ids[0] ?? null);
    close();
    useSession.setState({
      notice: {
        kind: "info",
        key: details === "" ? "import.done" : "import.doneSkipped",
        values: { count: ids.length, details },
      },
    });
  };

  return (
    <Modal
      title={t("import.title")}
      wide
      onCancel={close}
      actions={
        <>
          <button type="button" className="button" onClick={close}>
            {t("unsaved.cancel")}
          </button>
          <button
            type="button"
            className="button button-primary"
            disabled={count === 0}
            onClick={run}
          >
            {t("import.button")}
          </button>
        </>
      }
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
          <label className="field">
            {t("import.defaultType")}
            <select
              value={mapping.typeId}
              onChange={(event) => setMapping({ ...mapping, typeId: event.target.value })}
            >
              {usable.map((type) => (
                <option key={type.id} value={type.id}>
                  {type.name}
                </option>
              ))}
            </select>
          </label>
        ) : null}
      </div>

      {usable.length === 0 ? (
        <p className="field-error" role="alert">
          {t("import.noType")}
        </p>
      ) : (
        <p className="import-count" role="status">
          {t("import.willImport", { count })}
          {details === "" ? "" : ` ${t("import.skipLine", { details })}`}
        </p>
      )}
    </Modal>
  );
}
