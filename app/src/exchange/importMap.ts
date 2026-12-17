import type { Cue, CueType, FrameRate, ProjectDocument } from "../backend/port";
import { addCues, type NewCue } from "../document/cues";
import { parseCueNumber, parseFade } from "../document/cueText";
import { addCueType, checkNameAmong, findCueTypeByName } from "../document/cueTypes";
import { fitsCell } from "../osc/syntax";
import {
  exactFps,
  frameNumberFromTimecode,
  framesPerDay,
  parseTimecode,
} from "../timecode/timecode";

export type ImportField =
  "time" | "label" | "number" | "fade" | "note" | "type" | "osc" | "command";

export interface ImportMapping {
  header: boolean;
  columns: Partial<Record<ImportField, number>>;
  timeFormat: "timecode" | "seconds";
  /** The type used when no column names one, or its cell is empty. */
  typeId: string;
}

export interface ImportTarget {
  trackId: string;
  rate: FrameRate;
  offsetFrames: number;
  maxFrame: number | null;
  /** The cues the track has now: a row never lands on one of them. */
  existing?: readonly Cue[];
  /** The types shown in solo, or null when not in solo. */
  solo?: readonly string[] | null;
  /** The types hidden on the track. */
  hidden?: readonly string[];
}

export interface ImportResult {
  cues: (Omit<NewCue, "typeId"> & { typeName: string | null })[];
  newTypes: string[];
  skipped: {
    unreadable: number;
    outside: number;
    /** The cue's type is locked. */
    locked: number;
    /** The cue's type is hidden, or outside solo, so the cue would not show. */
    hidden: number;
    /** Same type and frame as a cue already there or an earlier row. */
    duplicate: number;
  };
}

export const MAX_NEW_TYPES = 32;

const NAMES: Record<ImportField, string[]> = {
  time: ["time", "timecode", "tc", "start"],
  label: ["label", "name", "cue name", "description"],
  number: ["cue", "cue id", "cue number", "number", "no"],
  fade: ["fade", "fade time"],
  note: ["note", "notes", "info", "comment"],
  type: ["type", "cue type"],
  osc: ["osc", "osc message"],
  command: ["command"],
};
const FIELDS = Object.keys(NAMES) as ImportField[];
const SECONDS = /^\d+(?:[.,]\d+)?$/;
const SAMPLE = 50;

const readsAsTimecode = (cell: string, rate: FrameRate) => parseTimecode(cell, rate).ok;
const readsAsSeconds = (cell: string) => SECONDS.test(cell);

function trimmed(rows: string[][], from: number, to: number): string[][] {
  return rows.slice(from, to).map((row) => row.map((cell) => cell.trim()));
}

// A column whose every filled cell passes `reads`, the first one that has any.
function firstColumn(rows: string[][], reads: (cell: string) => boolean): number | undefined {
  const width = Math.max(0, ...rows.map((row) => row.length));
  for (let column = 0; column < width; column++) {
    const cells = rows.map((row) => row[column] ?? "").filter((cell) => cell !== "");
    if (cells.length > 0 && cells.every(reads)) return column;
  }
  return undefined;
}

function namedColumns(row: string[]): Partial<Record<ImportField, number>> {
  const found: Partial<Record<ImportField, number>> = {};
  row.forEach((cell, column) => {
    const name = cell.trim().toLowerCase();
    const field = FIELDS.find(
      (candidate) => found[candidate] === undefined && NAMES[candidate].includes(name),
    );
    if (field) found[field] = column;
  });
  return found;
}

export function guessMapping(rows: string[][], rate: FrameRate, typeId: string): ImportMapping {
  const first = rows[0]?.map((cell) => cell.trim()) ?? [];
  const named = namedColumns(first);
  const reads = (cell: string) => readsAsTimecode(cell, rate) || readsAsSeconds(cell);
  const second = rows[1]?.map((cell) => cell.trim()) ?? [];
  // A first row that holds a time is a cue, even if one of its cells is called "Start" or "Note".
  const header = !first.some(reads) && (Object.keys(named).length > 0 || second.some(reads));
  const data = trimmed(rows, header ? 1 : 0, (header ? 1 : 0) + SAMPLE);
  const columns: Partial<Record<ImportField, number>> = header ? named : {};
  if (columns.time === undefined) {
    const time =
      firstColumn(data, (cell) => readsAsTimecode(cell, rate)) ?? firstColumn(data, readsAsSeconds);
    if (time !== undefined) columns.time = time;
  }
  if (!header && columns.time !== undefined) {
    const width = Math.max(0, ...data.map((row) => row.length));
    if (columns.time + 1 < width) columns.label = columns.time + 1;
  }
  const cells = data.map((row) => row[columns.time ?? -1] ?? "").filter((cell) => cell !== "");
  const timeFormat =
    cells.length > 0 &&
    !cells.some((cell) => readsAsTimecode(cell, rate)) &&
    cells.every(readsAsSeconds)
      ? "seconds"
      : "timecode";
  return { header, columns, timeFormat, typeId };
}

// A frame on the track, or null when the text is no time. `before` is true for a time ahead of the offset.
function frameOf(
  text: string,
  mapping: ImportMapping,
  target: ImportTarget,
): { frame: number } | { outside: true } | null {
  const day = framesPerDay(target.rate);
  let frame: number;
  if (mapping.timeFormat === "seconds") {
    if (!SECONDS.test(text)) return null;
    const [num, den] = exactFps(target.rate);
    frame = Math.round((Number(text.replace(",", ".")) * num) / den);
    if (!Number.isFinite(frame) || frame >= day) return { outside: true };
  } else {
    const tc = parseTimecode(text, target.rate);
    if (!tc.ok) return null;
    const shown = frameNumberFromTimecode(tc.value, target.rate);
    if (!shown.ok) return null;
    const delta = shown.value - target.offsetFrames;
    frame = delta >= 0 ? delta : delta + day;
    // With no length to check against, a time ahead of the offset counts only when it wraps past midnight soon.
    if (delta < 0 && target.maxFrame === null && frame > day / 2) return { outside: true };
  }
  if (target.maxFrame !== null && frame > target.maxFrame) return { outside: true };
  return { frame };
}

const key = (name: string) => name.trim().toLowerCase();

export function mapRows(
  rows: string[][],
  mapping: ImportMapping,
  target: ImportTarget,
  types: readonly CueType[],
): ImportResult {
  const result: ImportResult = {
    cues: [],
    newTypes: [],
    skipped: { unreadable: 0, outside: 0, locked: 0, hidden: 0, duplicate: 0 },
  };
  const byName = new Map(types.map((type) => [key(type.name), type]));
  const fallback = types.find((type) => type.id === mapping.typeId);
  const solo = target.solo ?? null;
  const hidden = new Set(target.hidden ?? []);
  const shown = (type: CueType) =>
    !hidden.has(type.id) && (solo === null || solo.includes(type.id));
  const taken = new Set((target.existing ?? []).map((cue) => `${cue.typeId}@${cue.frame}`));
  const added = new Map<string, string>();
  const cell = (row: string[], field: ImportField): string => {
    const column = mapping.columns[field];
    return column === undefined ? "" : (row[column] ?? "").trim();
  };
  // A message is kept as written: its spaces can be part of it. One too long to be a cell is not.
  const text = (row: string[], field: ImportField): string => {
    const column = mapping.columns[field];
    const value = column === undefined ? "" : (row[column] ?? "");
    return fitsCell(value) ? value : "";
  };

  for (const row of mapping.header ? rows.slice(1) : rows) {
    if (row.every((text) => text.trim() === "")) continue;
    const at = cell(row, "time") === "" ? null : frameOf(cell(row, "time"), mapping, target);
    if (at === null) {
      result.skipped.unreadable += 1;
      continue;
    }
    if ("outside" in at) {
      result.skipped.outside += 1;
      continue;
    }

    let type: CueType | undefined = fallback;
    let typeName: string | null = null;
    let identity = fallback?.id ?? "";
    let fresh: string | null = null;
    const named = cell(row, "type");
    if (named !== "") {
      const found = byName.get(key(named));
      const seen = added.get(key(named));
      if (found) {
        type = found;
        typeName = found.name;
        identity = found.id;
      } else if (seen !== undefined) {
        type = undefined;
        typeName = seen;
        identity = `new:${key(named)}`;
      } else if (checkNameAmong([], named) === null && result.newTypes.length < MAX_NEW_TYPES) {
        type = undefined;
        typeName = named;
        identity = `new:${key(named)}`;
        fresh = named;
      }
    }
    const isNew = typeName !== null && type === undefined;
    if (isNew ? solo !== null : !type || !shown(type)) {
      result.skipped.hidden += 1;
      continue;
    }
    if (type?.locked) {
      result.skipped.locked += 1;
      continue;
    }
    const slot = `${identity}@${at.frame}`;
    if (taken.has(slot)) {
      result.skipped.duplicate += 1;
      continue;
    }
    taken.add(slot);
    if (fresh !== null) {
      added.set(key(fresh), fresh);
      result.newTypes.push(fresh);
    }

    const number = parseCueNumber(cell(row, "number"));
    const fade = parseFade(cell(row, "fade"));
    result.cues.push({
      trackId: target.trackId,
      frame: at.frame,
      typeName,
      label: cell(row, "label"),
      note: cell(row, "note"),
      number: number.ok ? number.value : null,
      fadeUp: fade.ok ? fade.value.fadeUp : null,
      fadeDown: fade.ok ? fade.value.fadeDown : null,
      fadeToNext: fade.ok ? fade.value.fadeToNext : false,
      osc: text(row, "osc"),
      command: text(row, "command"),
    });
  }
  return result;
}

export function applyImport(
  doc: ProjectDocument,
  result: ImportResult,
  mapping: ImportMapping,
  newId: () => string,
): { doc: ProjectDocument; ids: string[] } {
  let next = doc;
  for (const name of result.newTypes) next = addCueType(next, name, newId);
  const cues: NewCue[] = [];
  for (const cue of result.cues) {
    const { typeName, ...rest } = cue;
    const typeId = typeName === null ? mapping.typeId : findCueTypeByName(next, typeName)?.id;
    if (typeId) cues.push({ ...rest, typeId });
  }
  return addCues(next, cues, newId);
}
