import {
  type CSSProperties,
  type KeyboardEvent,
  type MouseEvent,
  memo,
  type PointerEvent,
  type UIEvent,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";
import { flushSync } from "react-dom";
import { useTranslation } from "react-i18next";
import type { Cue, CueType, SizedColumn, Track } from "../backend/port";
import {
  type CellMove,
  type CellProblem,
  commitCell,
  isSkipped,
  nextCell,
  shownCells,
} from "../cues/cells";
import {
  beginEdit,
  type CueCell,
  endEdit,
  shownCues,
  tableCues,
  useCueSession,
} from "../cues/session";
import { currentCueIndex } from "../document/cueQueries";
import { formatFade, hasLineBreak, oneLine } from "../document/cueText";
import { anchorsOf } from "../document/followers";
import { useDocument } from "../document/store";
import { cellProblem } from "../osc/describe";
import { useServices } from "../services";
import { updateSection, useSettings } from "../settings/store";
import { modKey } from "../shortcuts/platform";
import {
  formatTimecode,
  frameAtSample,
  sampleAtFrame,
  timecodeFromFrameNumber,
  wrapFrame,
} from "../timecode/timecode";
import { rangeBetween } from "../timeline/cueGeometry";
import { trackPointer } from "../timeline/hooks";
import type { Transport } from "../transport/port";
import { CueDetails } from "./CueDetails";
import "./cueList.css";
import { renderPlan, scrollTopToShow, visibleRange } from "./cueWindow";

type Column = "time" | "type" | "label" | CueCell;

const DEFAULT_WIDTHS: Record<SizedColumn, number> = {
  // A monospaced timecode at the small size.
  time: 90,
  number: 36,
  type: 72,
  fade: 40,
  note: 56,
  trigger: 72,
  trigDelay: 76,
  osc: 140,
  command: 100,
};
// The default columns fit the side panel even beside a 17px scrollbar.
const LABEL_MIN_WIDTH = 48;
const ROW_HEIGHTS = { small: 22, medium: 28, large: 36 } as const;
// Rows drawn beyond the viewport so a quick scroll does not show blanks.
const OVERSCAN = 10;

function cellText(cue: Cue, cell: CueCell, tc: string): string {
  // The time needs the track; the TIME cell gives its own text.
  if (cell === "time") return "";
  if (cell === "type") return cue.typeId;
  if (cell === "number") return cue.number ?? "";
  if (cell === "fade") return formatFade(cue);
  if (cell === "trigger") return cue.trigger ? TRIGGER_NAMES[cue.trigger.kind] : tc;
  if (cell === "trigDelay")
    return cue.trigger ? String(Math.round(cue.trigger.delaySeconds * 10) / 10) : "";
  return cue[cell];
}

const TRIGGER_NAMES = { withPrevious: "F/O With", afterPrevious: "F/O After" } as const;

function timecodeOf(cue: Cue, track: Track): string {
  const frame = wrapFrame(cue.frame + track.offsetFrames, track.frameRate);
  return formatTimecode(timecodeFromFrameNumber(frame, track.frameRate));
}

// Only the index is read, so the list renders again when the current cue changes, not every frame.
function useCurrentIndex(transport: Transport, cues: readonly Cue[], track: Track | undefined) {
  const index = useCallback(() => {
    const state = transport.getState();
    if (!track || state.trackId !== track.id) return -1;
    const frame = frameAtSample(state.positionSamples, state.sampleRate, track.frameRate);
    return currentCueIndex(cues, frame);
  }, [transport, cues, track]);
  return useSyncExternalStore(transport.subscribe, index);
}

// By index, not scrollIntoView: the sticky header would cover a row scrolled to the top edge.
function showRow(list: HTMLElement, index: number, rowHeight: number) {
  if (index < 0) return;
  const head = list.querySelector<HTMLElement>(".cue-list-head")?.offsetHeight || rowHeight;
  const top = scrollTopToShow(index, rowHeight, head, list.scrollTop, list.clientHeight);
  if (top !== null) list.scrollTop = top;
}

export function CueList() {
  const { t } = useTranslation();
  const { transport } = useServices();
  const doc = useDocument((state) => state.document);
  const trackId = useDocument((state) => state.selectedTrackId);
  const selectedIds = useDocument((state) => state.selectedCueIds);
  const solo = useCueSession((state) => state.solo);
  const search = useCueSession((state) => state.search);
  const searchAsked = useCueSession((state) => state.searchAsked);
  const editing = useCueSession((state) => state.editing);
  const settings = useSettings((state) => state.settings.cues);
  const [resizing, setResizing] = useState<{ column: SizedColumn; width: number } | null>(null);
  const rows = useRef(new Map<string, HTMLElement>());
  const [list, setList] = useState<HTMLDivElement | null>(null);
  // null until measured: nothing is drawn then, so a first paint does not mount thousands of rows.
  const [viewport, setViewport] = useState<number | null>(null);
  const [scrollTop, setScrollTop] = useState(0);
  const rowHeight = ROW_HEIGHTS[settings.rowHeight];

  const track = doc.tracks.find((candidate) => candidate.id === trackId);
  const cues = useMemo(() => tableCues(doc, trackId, solo, search), [doc, trackId, solo, search]);
  const cueIds = useMemo(() => cues.map((cue) => cue.id), [cues]);
  const selectedSet = useMemo(() => new Set(selectedIds), [selectedIds]);
  const cells = useMemo(() => shownCells(settings.columns), [settings.columns]);
  const columns: Column[] = useMemo(() => {
    const tail = cells.filter((cell) => cell !== "number" && cell !== "label");
    return [
      "time",
      ...(cells.includes("number") ? (["number"] as const) : []),
      "type",
      "label",
      ...tail,
    ];
  }, [cells]);
  // The box keeps a cue an edit has just taken out of the search.
  const only = useMemo(() => {
    const id = selectedIds.length === 1 ? selectedIds[0] : undefined;
    return id === undefined ? undefined : doc.cues.find((cue) => cue.id === id);
  }, [doc, selectedIds]);
  const current = useCurrentIndex(transport, cues, track);
  const currentId = cues[current]?.id ?? null;
  // The grid's one Tab stop: the cell last walked to, else TIME of the current cue.
  const [at, setAt] = useState<{ cueId: string; column: Column } | null>(null);
  const kept = at && cueIds.includes(at.cueId) && columns.includes(at.column) ? at : null;
  const stopId = kept?.cueId ?? currentId ?? cueIds[0] ?? null;
  const stopColumn: Column = kept?.column ?? "time";
  const focusStop = useRef(false);
  const noteBox = useRef<HTMLTextAreaElement | null>(null);

  useLayoutEffect(() => {
    if (!list) {
      setViewport(null);
      return;
    }
    const measure = () => setViewport(list.clientHeight);
    measure();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(measure);
    observer.observe(list);
    return () => observer.disconnect();
  }, [list]);

  const latest = useRef({ cues, cueIds, cells, columns, track, transport });
  latest.current = { cues, cueIds, cells, columns, track, transport };

  const register = useCallback((cueId: string, element: HTMLElement | null) => {
    if (element) rows.current.set(cueId, element);
    else rows.current.delete(cueId);
  }, []);

  // The first click of a double-click picks the cell: the box it shows can scroll the list
  // before the second click, which may then land on another row or on the box itself.
  const firstClick = useRef<{ cueId: string; cell: CueCell; showsBox: boolean } | null>(null);
  const hadBox = useRef(false);
  const select = useCallback((event: MouseEvent, cue: Cue) => {
    const plain = !event.shiftKey && !modKey(event);
    if (event.detail > 1 && plain) return;
    const target = event.target instanceof Element ? event.target : null;
    const cell = target?.closest<HTMLElement>("[data-cell]")?.dataset.cell as CueCell | undefined;
    firstClick.current = {
      cueId: cue.id,
      cell: cell ?? "label",
      showsBox: plain && !hadBox.current,
    };
    const store = useDocument.getState();
    if (event.shiftKey) {
      const anchor = store.cueAnchorId ?? cue.id;
      store.selectCues(rangeBetween(latest.current.cues, anchor, cue.id), anchor);
    } else if (modKey(event)) {
      const picked = store.selectedCueIds;
      const has = new Set(picked).has(cue.id);
      store.selectCues(
        has ? picked.filter((id) => id !== cue.id) : [...picked, cue.id],
        has ? store.cueAnchorId : cue.id,
      );
    } else {
      store.selectCues([cue.id], cue.id);
    }
  }, []);

  const seekTo = useCallback((cue: Cue) => {
    const { track: shown, transport: audio } = latest.current;
    if (!shown) return;
    const { sampleRate } = audio.getState();
    audio.seek(sampleAtFrame(cue.frame, sampleRate, shown.frameRate));
  }, []);

  const move = useCallback((from: { cueId: string; cell: CueCell }, direction: CellMove) => {
    const { cells: typed, transport: audio } = latest.current;
    // The order after the change just applied, which the last render has not seen yet.
    const ids = shownCues().map((cue) => cue.id);
    // TIME is left out of Tab's round so the other cells keep theirs; from it, Tab goes on to
    // the row's first cell, and Up and Down stay in TIME.
    const shown: readonly CueCell[] = from.cell === "time" ? ["time", ...typed] : typed;
    let next = nextCell(ids, shown, from, direction);
    // A blank TRIGDELAY has nothing to type: go on to the cell after it.
    while (next && isSkipped(next.cueId, next.cell)) next = nextCell(ids, shown, next, direction);
    if (next && beginEdit(next.cueId, next.cell, { transport: audio })) return;
    endEdit({ transport: audio });
    rows.current.get(from.cueId)?.querySelector<HTMLElement>(`[data-cell="${from.cell}"]`)?.focus();
  }, []);

  // A note on several lines opens in the details box, which keeps its line breaks.
  const open = useCallback((cueId: string, cell: CueCell) => {
    const cue = latest.current.cues.find((one) => one.id === cueId);
    if (cell !== "note" || !cue || !hasLineBreak(cue.note)) {
      beginEdit(cueId, cell, { transport: latest.current.transport });
      return;
    }
    const store = useDocument.getState();
    if (store.selectedCueIds.length !== 1 || store.selectedCueIds[0] !== cueId) {
      flushSync(() => store.selectCues([cueId], cueId));
    }
    noteBox.current?.focus();
  }, []);

  const openClicked = useCallback(
    (cueId: string, cell: CueCell) => {
      const first = firstClick.current;
      firstClick.current = null;
      open(first?.cueId ?? cueId, first?.cell ?? cell);
    },
    [open],
  );

  // The second click of a double-click begun on a row lands on the box that row just opened.
  const clickOnBox = useCallback(
    (event: MouseEvent) => {
      const first = firstClick.current;
      const ends = event.type === "click";
      if (event.detail < 2 || !first?.showsBox) {
        if (ends) firstClick.current = null;
        return;
      }
      // Kept from the box's fields, which would take the keyboard and pause playback.
      event.preventDefault();
      event.stopPropagation();
      if (ends) firstClick.current = null;
      else open(first.cueId, first.cell);
    },
    [open],
  );

  const reached = useCallback((cueId: string, column: Column) => {
    setAt((was) => (was?.cueId === cueId && was.column === column ? was : { cueId, column }));
  }, []);

  // Stopped here: in the grid the arrows walk the cells instead of nudging the playhead.
  const cellKey = useCallback(
    (event: KeyboardEvent, cueId: string, column: Column) => {
      if (event.target !== event.currentTarget) return;
      const { cueIds: ids, columns: shown } = latest.current;
      if (event.key === "Enter" || event.key === "F2") {
        event.preventDefault();
        open(cueId, column);
        return;
      }
      // Shift, Alt and Mod arrows are the nudge shortcuts: leave them to the window.
      if (event.shiftKey || event.altKey || event.ctrlKey || event.metaKey) return;
      const row = ids.indexOf(cueId);
      const col = shown.indexOf(column);
      const last = shown.length - 1;
      const to: [number, number] | null =
        event.key === "ArrowLeft"
          ? [row, Math.max(0, col - 1)]
          : event.key === "ArrowRight"
            ? [row, Math.min(last, col + 1)]
            : event.key === "Home"
              ? [row, 0]
              : event.key === "End"
                ? [row, last]
                : event.key === "ArrowUp"
                  ? [Math.max(0, row - 1), col]
                  : event.key === "ArrowDown"
                    ? [Math.min(ids.length - 1, row + 1), col]
                    : null;
      if (!to) return;
      event.preventDefault();
      event.stopPropagation();
      const id = ids[to[0]];
      const next = shown[to[1]];
      if (!id || !next) return;
      if (id !== cueId) useDocument.getState().selectCues([id], id);
      focusStop.current = true;
      setAt({ cueId: id, column: next });
    },
    [open],
  );

  // biome-ignore lint/correctness/useExhaustiveDependencies: only a cell walked to takes focus
  useLayoutEffect(() => {
    if (!focusStop.current || !kept) return;
    focusStop.current = false;
    if (list) showRow(list, latest.current.cueIds.indexOf(kept.cueId), rowHeight);
    rows.current
      .get(kept.cueId)
      ?.querySelector<HTMLElement>(`[data-cell="${kept.column}"]`)
      ?.focus();
  }, [kept]);

  // The box takes room from the list: the row it is for stays in view.
  const boxFor = only?.id ?? null;
  // biome-ignore lint/correctness/useExhaustiveDependencies: only the box appearing scrolls
  useLayoutEffect(() => {
    const appeared = boxFor !== null && !hadBox.current;
    hadBox.current = boxFor !== null;
    if (appeared && list) showRow(list, latest.current.cueIds.indexOf(boxFor), rowHeight);
  }, [boxFor]);

  // The browser clamps the position of a list that got shorter, not always with a scroll event.
  // biome-ignore lint/correctness/useExhaustiveDependencies: these are what change the clamp
  useLayoutEffect(() => {
    if (!list) return;
    const top = list.scrollTop;
    if (Math.floor(top / rowHeight) !== Math.floor(scrollTop / rowHeight)) setScrollTop(top);
  }, [list, cues.length, rowHeight, viewport, scrollTop]);

  const onScroll = (event: UIEvent<HTMLDivElement>) => {
    const top = event.currentTarget.scrollTop;
    if (Math.floor(top / rowHeight) !== Math.floor(scrollTop / rowHeight)) setScrollTop(top);
  };

  useEffect(() => {
    if (!currentId || !settings.autoScroll || transport.getState().status !== "playing") return;
    const row = rows.current.get(currentId);
    if (row) {
      row.scrollIntoView?.({ block: "nearest" });
      return;
    }
    // Scrolled far away: the row is not drawn, so put it in view by position.
    if (list) showRow(list, latest.current.cueIds.indexOf(currentId), rowHeight);
  }, [currentId, settings.autoScroll, transport, list, rowHeight]);

  // WebKitGTK does not scroll the list when the opened cell's input takes focus.
  const editingId = editing?.cueId ?? null;
  const editingCell = editing?.cell ?? null;
  // biome-ignore lint/correctness/useExhaustiveDependencies: only a newly opened cell scrolls
  useLayoutEffect(() => {
    if (!list || !editingId || !editingCell) return;
    showRow(list, latest.current.cueIds.indexOf(editingId), rowHeight);
    // Vertical is settled by now, so "nearest" only scrolls sideways.
    rows.current
      .get(editingId)
      ?.querySelector<HTMLElement>(`[data-cell="${editingCell}"]`)
      ?.scrollIntoView?.({ block: "nearest", inline: "nearest" });
  }, [editingId, editingCell]);

  if (!track) return <p className="hint">{t("cueList.noTrack")}</p>;

  const widthOf = (column: SizedColumn) =>
    resizing?.column === column
      ? resizing.width
      : (settings.columnWidths[column] ?? DEFAULT_WIDTHS[column]);
  const template = columns
    .map((column) =>
      column === "label" ? `minmax(${LABEL_MIN_WIDTH}px, 1fr)` : `${widthOf(column)}px`,
    )
    .join(" ");

  const resize = (event: PointerEvent, column: SizedColumn) => {
    if (event.button !== 0) return;
    event.preventDefault();
    const startX = event.clientX;
    const startWidth = widthOf(column);
    let width = startWidth;
    trackPointer(
      (move) => {
        width = Math.min(600, Math.max(40, Math.round(startWidth + move.clientX - startX)));
        setResizing({ column, width });
      },
      (end) => {
        setResizing(null);
        if (end.type === "pointercancel" || width === startWidth) return;
        const widths = useSettings.getState().settings.cues.columnWidths;
        void updateSection("cues", { columnWidths: { ...widths, [column]: width } });
      },
    );
  };

  const types = new Map(doc.cueTypes.map((type) => [type.id, type]));
  const range =
    viewport === null
      ? { first: 0, last: 0 }
      : visibleRange(scrollTop, viewport, rowHeight, cues.length, OVERSCAN);
  const editingIndex = editing ? cueIds.indexOf(editing.cueId) : -1;
  // The Tab stop's row stays drawn, or Tab would pass the grid by.
  const stopIndex = stopId ? cueIds.indexOf(stopId) : -1;
  const plan = renderPlan(range, cues.length, [editingIndex, stopIndex]);
  return (
    <>
      {search !== null ? (
        <CueSearch
          text={search}
          asked={searchAsked}
          onDone={() => list?.querySelector<HTMLElement>('[role="grid"] [tabindex="0"]')?.focus()}
        />
      ) : null}
      <div
        className="cue-list"
        ref={setList}
        onScroll={onScroll}
        onClickCapture={(event) => {
          const target = event.target instanceof Element ? event.target : null;
          if (event.detail === 1 && !target?.closest(".cue-list-row")) firstClick.current = null;
        }}
      >
        <table
          className="cue-list-table"
          // biome-ignore lint/a11y/noNoninteractiveElementToInteractiveRole: cells are edited in place, which a grid is for
          role="grid"
          aria-label={t("cueList.label")}
          aria-rowcount={cues.length + 1}
          onBlur={(event) => {
            if (!event.currentTarget.contains(event.relatedTarget as Node | null)) setAt(null);
          }}
          style={
            {
              "--cue-columns": template,
              "--row-height": `${ROW_HEIGHTS[settings.rowHeight]}px`,
            } as CSSProperties
          }
        >
          <thead>
            <tr className="cue-list-head" aria-rowindex={1}>
              {columns.map((column) => (
                <th key={column} scope="col" className="cue-list-header">
                  {t(`cueList.columns.${column}`)}
                  {column !== "label" ? (
                    // biome-ignore lint/a11y/useSemanticElements: a drag handle, not a rule between sections
                    <div
                      role="separator"
                      aria-orientation="vertical"
                      aria-label={t("cueList.resize", { column: t(`cueList.columns.${column}`) })}
                      className="cue-list-resize"
                      onPointerDown={(event) => resize(event, column)}
                    />
                  ) : null}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {plan.map((item, position) => {
              if (item.kind === "gap") {
                return (
                  // biome-ignore lint/a11y/noAriaHiddenOnFocusable: a spacer row has nothing to focus
                  <tr
                    // biome-ignore lint/suspicious/noArrayIndexKey: gaps have no identity, only a place
                    key={`gap-${position}`}
                    aria-hidden="true"
                    className="cue-list-spacer"
                    style={{ height: item.rows * rowHeight }}
                  />
                );
              }
              const cue = cues[item.index];
              if (!cue) return null;
              return (
                <CueRow
                  key={cue.id}
                  cue={cue}
                  index={item.index}
                  type={types.get(cue.typeId)}
                  track={track}
                  columns={columns}
                  current={cue.id === currentId}
                  selected={selectedSet.has(cue.id)}
                  editingCell={editing?.cueId === cue.id && !editing.box ? editing.cell : null}
                  stop={cue.id === stopId ? stopColumn : null}
                  register={register}
                  onCellKey={cellKey}
                  onCellFocus={reached}
                  onSelect={select}
                  onSeek={seekTo}
                  onDoubleClick={openClicked}
                  onMove={move}
                />
              );
            })}
          </tbody>
        </table>
        {cues.length === 0 ? (
          <p className="hint">
            {search?.trim() ? t("cueList.noMatch", { text: search.trim() }) : t("cueList.empty")}
          </p>
        ) : null}
      </div>
      {only ? (
        <CueDetails
          onClickCapture={clickOnBox}
          cue={only}
          locked={types.get(only.typeId)?.locked ?? false}
          noteRef={noteBox}
          onDone={(field) => {
            const row = rows.current.get(only.id);
            const at = row?.querySelector<HTMLElement>(`[data-cell="${field}"]`);
            (at ?? row?.querySelector<HTMLElement>('[data-cell="time"]'))?.focus();
          }}
        />
      ) : null}
    </>
  );
}

function CueSearch({ text, asked, onDone }: { text: string; asked: number; onDone(): void }) {
  const { t } = useTranslation();
  const input = useRef<HTMLInputElement>(null);
  // biome-ignore lint/correctness/useExhaustiveDependencies: each Find asks for the keyboard again
  useEffect(() => input.current?.focus(), [asked]);
  return (
    <input
      ref={input}
      type="search"
      className="cue-search"
      aria-label={t("cueList.search")}
      value={text}
      onChange={(event) => useCueSession.setState({ search: event.target.value })}
      onBlur={() => {
        if (useCueSession.getState().search?.trim() === "")
          useCueSession.setState({ search: null });
      }}
      onKeyDown={(event) => {
        if (event.key !== "Escape") return;
        event.preventDefault();
        event.stopPropagation();
        useCueSession.setState({ search: null });
        onDone();
      }}
    />
  );
}

interface CueRowProps {
  cue: Cue;
  index: number;
  type: CueType | undefined;
  track: Track;
  columns: readonly Column[];
  current: boolean;
  selected: boolean;
  editingCell: CueCell | null;
  /** The column whose cell is the grid's Tab stop, in this row. */
  stop: Column | null;
  register(cueId: string, element: HTMLElement | null): void;
  onCellKey(event: KeyboardEvent, cueId: string, column: Column): void;
  onCellFocus(cueId: string, column: Column): void;
  onSelect(event: MouseEvent, cue: Cue): void;
  onSeek(cue: Cue): void;
  onDoubleClick(cueId: string, cell: CueCell): void;
  onMove(from: { cueId: string; cell: CueCell }, direction: CellMove): void;
}

const CueRow = memo(function CueRow(props: CueRowProps) {
  const { cue, type, track, columns, current, selected, editingCell, stop, register } = props;
  const { t } = useTranslation();
  const locked = type?.locked ?? false;
  const edit = (cell: CueCell) => props.onDoubleClick(cue.id, cell);
  const ref = useCallback(
    (element: HTMLElement | null) => register(cue.id, element),
    [register, cue.id],
  );

  return (
    <tr
      ref={ref}
      className="cue-list-row"
      data-cue-id={cue.id}
      aria-rowindex={props.index + 2}
      data-locked={locked ? "true" : undefined}
      aria-selected={selected}
      aria-current={current ? "true" : undefined}
      onClick={(event) => props.onSelect(event, cue)}
    >
      {columns.map((column) => {
        if (column === "time") {
          // A follow-on cue's time comes from the cue it follows, so it cannot be typed.
          const follows = cue.trigger !== null;
          return (
            // biome-ignore lint/a11y/useAriaPropsSupportedByRole: a td of the role="grid" table is a gridcell
            <td
              key={column}
              data-cell="time"
              tabIndex={stop === "time" ? 0 : -1}
              className="cue-list-cell"
              data-readonly={follows ? "true" : undefined}
              aria-readonly={follows ? true : undefined}
              title={follows ? t("cueList.timeFollows") : undefined}
              onDoubleClick={() => edit("time")}
              onFocus={() => props.onCellFocus(cue.id, "time")}
              onKeyDown={(event) => props.onCellKey(event, cue.id, "time")}
            >
              {editingCell === "time" ? (
                <CellEditor
                  cue={cue}
                  cell="time"
                  label={t("cueList.columns.time")}
                  opened={timecodeOf(cue, track)}
                  onMove={props.onMove}
                />
              ) : (
                <button
                  type="button"
                  tabIndex={-1}
                  className="cue-list-time tabular"
                  onClick={() => props.onSeek(cue)}
                >
                  {timecodeOf(cue, track)}
                </button>
              )}
            </td>
          );
        }
        if (column === "type") {
          return (
            <td
              key={column}
              data-cell="type"
              tabIndex={stop === "type" ? 0 : -1}
              title={type?.name}
              className="cue-list-cell cue-list-type"
              onDoubleClick={() => edit("type")}
              onFocus={() => props.onCellFocus(cue.id, "type")}
              onKeyDown={(event) => props.onCellKey(event, cue.id, "type")}
              style={{ "--type": type?.color } as CSSProperties}
            >
              {editingCell === "type" ? (
                <CellEditor
                  cue={cue}
                  cell="type"
                  label={t("cueList.columns.type")}
                  onMove={props.onMove}
                />
              ) : (
                type?.name
              )}
            </td>
          );
        }
        // An empty OSC cell sends the message of its type, and is read as that.
        const inherited = column === "osc" && cue.osc === "" ? (type?.osc ?? "") : "";
        const problem = column === "osc" ? cellProblem(t, inherited || cue.osc) : null;
        const text = cellText(cue, column, t("cueList.trigger.tc"));
        return (
          <td
            key={column}
            data-cell={column}
            tabIndex={stop === column ? 0 : -1}
            data-invalid={problem ? "true" : undefined}
            title={problem ?? (editingCell === column ? undefined : text || undefined)}
            className={`cue-list-cell cue-list-${column}`}
            onDoubleClick={() => edit(column)}
            onFocus={() => props.onCellFocus(cue.id, column)}
            onKeyDown={(event) => props.onCellKey(event, cue.id, column)}
          >
            {editingCell === column ? (
              <CellEditor
                cue={cue}
                cell={column}
                label={t(`cueList.columns.${column}`)}
                onMove={props.onMove}
              />
            ) : inherited ? (
              <span className="cue-list-inherited" title={`${inherited}\n${t("cueList.fromType")}`}>
                {inherited}
              </span>
            ) : column === "note" ? (
              oneLine(text)
            ) : (
              text
            )}
          </td>
        );
      })}
    </tr>
  );
});

interface CellEditorProps {
  cue: Cue;
  cell: CueCell;
  label: string;
  /** The text the cell opens with, for a cell whose text is not the cue's own field. */
  opened?: string;
  onMove(from: { cueId: string; cell: CueCell }, direction: CellMove): void;
}

function CellEditor({ cue, cell, label, opened: shown, onMove }: CellEditorProps) {
  const { t } = useTranslation();
  const { transport } = useServices();
  const [problem, setProblem] = useState<CellProblem | null>(null);
  const input = useRef<HTMLInputElement & HTMLSelectElement>(null);
  const finished = useRef(false);
  // An untouched cell saves nothing: its text may be rounded, as TRIGDELAY is.
  const [opened] = useState(
    () => shown ?? (cell === "trigger" ? (cue.trigger?.kind ?? "tc") : cellText(cue, cell, "")),
  );
  // What is wrong with the message so far, said while it is typed.
  const [draft, setDraft] = useState(opened);
  const hint = cell === "osc" ? cellProblem(t, draft) : null;
  // `confirmed` is Enter: with several cues selected it gives them this type even unchanged,
  // since they may not have it yet. Tab and leaving the cell save only a change.
  const save = (confirmed = false) => {
    const text = input.current?.value ?? "";
    const several =
      confirmed && cell === "type" && useDocument.getState().selectedCueIds.length >= 2;
    return text === opened && !several ? null : commitCell(cue.id, cell, text);
  };
  const from = { cueId: cue.id, cell };
  // The first cue of its type has nothing to follow.
  const canFollow =
    cell === "trigger" && anchorsOf(useDocument.getState().document, [cue.id]).has(cue.id);

  useEffect(() => {
    input.current?.focus();
    input.current?.select?.();
  }, []);

  const close = () => {
    finished.current = true;
    const owner = input.current?.closest<HTMLElement>("td");
    endEdit({ transport });
    owner?.focus();
  };
  const apply = (confirmed = false): boolean => {
    const found = save(confirmed);
    setProblem(found);
    return found === null;
  };

  const onKeyDown = (event: KeyboardEvent<HTMLInputElement | HTMLSelectElement>) => {
    // Enter or an arrow here confirms what an input method is still composing.
    if (event.nativeEvent.isComposing) return;
    // In a list the arrows pick an option; Enter or Tab leaves, as in other cells.
    const list = cell === "trigger" || cell === "type";
    if (list && (event.key === "ArrowUp" || event.key === "ArrowDown")) return;
    const direction: CellMove | null =
      event.key === "Tab"
        ? event.shiftKey
          ? "previous"
          : "next"
        : event.key === "ArrowUp"
          ? "up"
          : event.key === "ArrowDown"
            ? "down"
            : null;
    if (event.key === "Enter") {
      event.preventDefault();
      if (apply(true)) close();
    } else if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      close();
    } else if (direction) {
      event.preventDefault();
      if (!apply()) return;
      finished.current = true;
      onMove(from, direction);
    }
  };

  const common = {
    className: "cue-list-input",
    "aria-label": label,
    "aria-invalid": problem ? (true as const) : undefined,
    onKeyDown,
    onChange: (event: { target: { value: string } }) => setDraft(event.target.value),
    onClick: (event: { stopPropagation(): void }) => event.stopPropagation(),
    onDoubleClick: (event: { stopPropagation(): void }) => event.stopPropagation(),
    onBlur: () => {
      // Leaving the cell keeps a good value and drops a refused one.
      // The whole window lost focus: the cell stays open for when it comes back.
      if (finished.current || !document.hasFocus()) return;
      save();
      finished.current = true;
      endEdit({ transport });
    },
  };

  return (
    <>
      {cell === "trigger" ? (
        <select ref={input} defaultValue={opened} {...common}>
          <option value="tc">{t("cueList.trigger.tc")}</option>
          {canFollow ? (
            <>
              <option value="withPrevious">{t("cueList.trigger.withPrevious")}</option>
              <option value="afterPrevious">{t("cueList.trigger.afterPrevious")}</option>
            </>
          ) : null}
        </select>
      ) : cell === "type" ? (
        // A locked type takes no cues, so it is not offered.
        <select ref={input} defaultValue={opened} {...common}>
          {useDocument
            .getState()
            .document.cueTypes.filter((type) => !type.locked)
            .map((type) => (
              <option key={type.id} value={type.id}>
                {type.name}
              </option>
            ))}
        </select>
      ) : (
        <input ref={input} type="text" defaultValue={opened} {...common} />
      )}
      {problem ? (
        <span className="cue-list-problem" role="alert">
          {t(`cueList.problems.${problem}`)}
        </span>
      ) : hint ? (
        <span className="cue-list-problem" role="status">
          {hint}
        </span>
      ) : null}
    </>
  );
}
