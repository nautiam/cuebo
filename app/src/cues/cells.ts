import type { Settings, Track, TriggerKind } from "../backend/port";
import { trackCues } from "../document/cueQueries";
import { editableCueIds, moveCues } from "../document/cues";
import {
  hasLineBreak,
  numberSeries,
  parseCueNumber,
  parseFade,
  parseRenumber,
} from "../document/cueText";
import { MAX_TRIGGER_DELAY_SECONDS, resolveFollowers } from "../document/followers";
import { useDocument } from "../document/store";
import { fitsCell } from "../osc/syntax";
import { frameNumberFromTimecode, framesPerDay, parseTimecode } from "../timecode/timecode";
import { selectedTrackBounds } from "./bounds";
import { type CueCell, useCueSession } from "./session";

export type CellProblem =
  | "number"
  | "fadeFormat"
  | "fadeRange"
  | "trigDelay"
  | "locked"
  | "tooLong"
  | "timeFormat"
  | "timeDropped"
  | "timeBefore"
  | "timeAfter"
  | "followerAfter"
  | "follower";
export type CellMove = "next" | "previous" | "up" | "down";

/** The cells a person can type in, left to right. */
export function shownCells(columns: Settings["cues"]["columns"]): CueCell[] {
  const shown = (id: string) => columns.some((column) => column.id === id && column.shown);
  const after = columns
    .filter((column) => column.shown && column.id !== "number")
    .flatMap((column): CueCell[] =>
      column.id === "trigger" ? ["trigger", "trigDelay"] : [column.id],
    );
  return [...(shown("number") ? (["number"] as const) : []), "label", ...after];
}

export function nextCell(
  cueIds: readonly string[],
  cells: readonly CueCell[],
  from: { cueId: string; cell: CueCell },
  move: CellMove,
): { cueId: string; cell: CueCell } | null {
  const row = cueIds.indexOf(from.cueId);
  const column = cells.indexOf(from.cell);
  if (row < 0 || column < 0) return null;
  const at = (r: number, c: number) => {
    const cueId = cueIds[r];
    const cell = cells[c];
    return cueId !== undefined && cell !== undefined ? { cueId, cell } : null;
  };
  switch (move) {
    case "up":
      return at(row - 1, column);
    case "down":
      return at(row + 1, column);
    case "next":
      return column + 1 < cells.length ? at(row, column + 1) : at(row + 1, 0);
    case "previous":
      return column > 0 ? at(row, column - 1) : at(row - 1, cells.length - 1);
  }
}

/** A cell with nothing in it to type: Tab goes past it. */
export function isSkipped(cueId: string, cell: CueCell): boolean {
  if (cell !== "trigDelay" && cell !== "time" && cell !== "note") return false;
  const cue = useDocument.getState().document.cues.find((one) => one.id === cueId);
  if (!cue) return false;
  // A note on several lines is edited in the details box.
  if (cell === "note") return hasLineBreak(cue.note);
  // A TC cue has no delay to type; a follow-on cue's time cannot be typed.
  return cell === "trigDelay" ? cue.trigger === null : cue.trigger !== null;
}

/** Whether moving `cueId` by `delta` would carry one of its followers past `maxFrame`. */
function pushesFollowerPastEnd(cueId: string, delta: number, maxFrame: number): boolean {
  const before = useDocument.getState().document;
  const after = resolveFollowers(before, moveCues(before, [cueId], delta, null));
  const old = new Map(before.cues.map((cue) => [cue.id, cue.frame]));
  // Only a cue pushed later counts, so a follower already past the end can still be pulled back.
  return after.cues.some(
    (cue) => cue.id !== cueId && cue.frame > maxFrame && cue.frame > (old.get(cue.id) ?? 0),
  );
}

const DELAY = /^\d+(?:[.,]\d+)?$/;

// The selected cues in list order when `cueId` is one of several, else null.
function selectionWith(cueId: string): string[] | null {
  const { document, selectedTrackId, selectedCueIds } = useDocument.getState();
  const chosen = new Set(selectedCueIds);
  if (chosen.size < 2 || !chosen.has(cueId)) return null;
  const rows = trackCues(document, selectedTrackId, useCueSession.getState().solo);
  return rows.filter((cue) => chosen.has(cue.id)).map((cue) => cue.id);
}

function renumberTargets(cueId: string): string[] {
  const chosen = selectionWith(cueId);
  if (chosen) return chosen;
  const { document, selectedTrackId } = useDocument.getState();
  const rows = trackCues(document, selectedTrackId, useCueSession.getState().solo);
  const from = rows.findIndex((cue) => cue.id === cueId);
  const typeId = rows[from]?.typeId;
  return rows
    .slice(Math.max(from, 0))
    .filter((cue) => cue.typeId === typeId)
    .map((cue) => cue.id);
}

/**
 * The frame of the track that a typed time names: the time is read as the list shows it, with
 * the track's offset, so the offset is taken off. A time that comes out before the start is
 * tried one day later, since the list wraps times at 24 hours for a track that crosses midnight.
 */
export function cueFrameOfTime(
  text: string,
  track: Track,
  maxFrame: number | null,
): { ok: true; frame: number } | { ok: false; problem: CellProblem } {
  const parsed = parseTimecode(text, track.frameRate);
  if (!parsed.ok) {
    return { ok: false, problem: parsed.error === "droppedFrame" ? "timeDropped" : "timeFormat" };
  }
  const number = frameNumberFromTimecode(parsed.value, track.frameRate);
  if (!number.ok) return { ok: false, problem: "timeFormat" };
  let frame = number.value - track.offsetFrames;
  if (frame < 0) {
    const wrapped = frame + framesPerDay(track.frameRate);
    // Only a known length tells a time past midnight from one before the start.
    if (maxFrame === null || wrapped > maxFrame) return { ok: false, problem: "timeBefore" };
    frame = wrapped;
  }
  if (maxFrame !== null && frame > maxFrame) return { ok: false, problem: "timeAfter" };
  return { ok: true, frame };
}

/** Applies what was typed in a cell as one undo step; returns why it was refused, if it was. */
export function commitCell(cueId: string, cell: CueCell, text: string): CellProblem | null {
  const store = useDocument.getState();
  const cue = store.document.cues.find((candidate) => candidate.id === cueId);
  if (!cue) return null;
  if (store.document.cueTypes.find((type) => type.id === cue.typeId)?.locked) return "locked";

  switch (cell) {
    case "time": {
      if (cue.trigger !== null) return "follower";
      const bounds = selectedTrackBounds();
      const track = store.document.tracks.find((one) => one.id === cue.trackId);
      if (!track) return null;
      const maxFrame = bounds?.track.id === track.id ? bounds.maxFrame : null;
      const found = cueFrameOfTime(text, track, maxFrame);
      if (!found.ok) return found.problem;
      if (maxFrame !== null && pushesFollowerPastEnd(cueId, found.frame - cue.frame, maxFrame)) {
        return "followerAfter";
      }
      // The same move as dragging the pin: its followers come along.
      store.moveCues([cueId], found.frame - cue.frame, maxFrame);
      if (!useDocument.getState().selectedCueIds.includes(cueId)) {
        useDocument.getState().selectCues([cueId], cueId);
      }
      return null;
    }
    case "label":
      store.updateCue(cueId, { label: text.trim() });
      return null;
    case "note":
      store.updateCue(cueId, { note: text.trim() });
      return null;
    case "osc":
    case "command": {
      const kept = text.trim();
      if (!fitsCell(kept)) return "tooLong";
      if (cell === "osc") store.setCueOsc(cueId, kept);
      else store.setCueCommand(cueId, kept);
      return null;
    }
    case "fade": {
      const fade = parseFade(text);
      if (!fade.ok) return fade.error === "range" ? "fadeRange" : "fadeFormat";
      store.updateCue(cueId, fade.value);
      return null;
    }
    case "type":
      store.setCueType(selectionWith(cueId) ?? [cueId], text);
      return null;
    case "trigger": {
      store.setCueTrigger([cueId], text === "tc" ? null : (text as TriggerKind));
      return null;
    }
    case "trigDelay": {
      const trimmed = text.trim();
      const seconds =
        trimmed === "" ? 0 : DELAY.test(trimmed) ? Number(trimmed.replace(",", ".")) : NaN;
      if (!(seconds <= MAX_TRIGGER_DELAY_SECONDS)) return "trigDelay";
      store.setCueTriggerDelay([cueId], Math.round(seconds * 1000) / 1000);
      return null;
    }
    case "number": {
      const series = parseRenumber(text);
      if (series) {
        const ids = renumberTargets(cueId);
        const count = editableCueIds(useDocument.getState().document, ids).length;
        const last = numberSeries(series.start, series.step, count).at(-1) ?? series.start;
        if (!parseCueNumber(last).ok) return "number";
        store.renumberCues(ids, series.start, series.step);
        return null;
      }
      const number = parseCueNumber(text);
      if (!number.ok) return "number";
      store.updateCue(cueId, { number: number.value });
      return null;
    }
  }
}
