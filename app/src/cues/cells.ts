import type { Settings, TriggerKind } from "../backend/port";
import { trackCues } from "../document/cueQueries";
import { parseCueNumber, parseFade, parseRenumber } from "../document/cueText";
import { MAX_TRIGGER_DELAY_SECONDS } from "../document/followers";
import { useDocument } from "../document/store";
import { fitsCell } from "../osc/syntax";
import { type CueCell, useCueSession } from "./session";

export type CellProblem =
  "number" | "fadeFormat" | "fadeRange" | "trigDelay" | "locked" | "tooLong";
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
  if (cell !== "trigDelay") return false;
  const cue = useDocument.getState().document.cues.find((one) => one.id === cueId);
  return cue?.trigger === null;
}

const DELAY = /^\d+(?:[.,]\d+)?$/;

function renumberTargets(cueId: string): string[] {
  const { document, selectedTrackId, selectedCueIds } = useDocument.getState();
  const rows = trackCues(document, selectedTrackId, useCueSession.getState().solo);
  const chosen = new Set(selectedCueIds);
  if (chosen.size >= 2 && chosen.has(cueId)) {
    return rows.filter((cue) => chosen.has(cue.id)).map((cue) => cue.id);
  }
  const from = rows.findIndex((cue) => cue.id === cueId);
  const typeId = rows[from]?.typeId;
  return rows
    .slice(Math.max(from, 0))
    .filter((cue) => cue.typeId === typeId)
    .map((cue) => cue.id);
}

/** Applies what was typed in a cell as one undo step; returns why it was refused, if it was. */
export function commitCell(cueId: string, cell: CueCell, text: string): CellProblem | null {
  const store = useDocument.getState();
  const cue = store.document.cues.find((candidate) => candidate.id === cueId);
  if (!cue) return null;
  if (store.document.cueTypes.find((type) => type.id === cue.typeId)?.locked) return "locked";

  switch (cell) {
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
        store.renumberCues(renumberTargets(cueId), series.start, series.step);
        return null;
      }
      const number = parseCueNumber(text);
      if (!number.ok) return "number";
      store.updateCue(cueId, { number: number.value });
      return null;
    }
  }
}
