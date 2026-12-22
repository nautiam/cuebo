import type { Cue, ProjectDocument, Table, Track } from "../backend/port";
import { formatFade } from "../document/cueText";
import { formatTimecode, timecodeFromFrameNumber, wrapFrame } from "../timecode/timecode";
import { chamsysRows } from "./chamsys";
import { cueSheetHtml } from "./cueSheet";
import { grandma3Xml } from "./grandma3";
import { reaperRows } from "./reaper";

/** Track, Time (offset added), Cue, Type, Label, Fade, Note: what is copied as text too. */
export function cueRow(doc: ProjectDocument, cue: Cue): string[] {
  const track = doc.tracks.find((candidate) => candidate.id === cue.trackId);
  const type = doc.cueTypes.find((candidate) => candidate.id === cue.typeId);
  const time = track
    ? formatTimecode(
        timecodeFromFrameNumber(
          wrapFrame(cue.frame + track.offsetFrames, track.frameRate),
          track.frameRate,
        ),
      )
    : "";
  return [
    track?.name ?? "",
    time,
    cue.number ?? "",
    type?.name ?? "",
    cue.label,
    formatFade(cue),
    cue.note,
  ];
}

export const EXPORT_HEADER = [
  "Track",
  "Time",
  "Cue",
  "Type",
  "Label",
  "Fade",
  "Note",
  "OSC",
  "COMMAND",
] as const;

/** What a file of cues holds for one cue: `cueRow`, then its OSC message and its command. */
const fileRow = (doc: ProjectDocument, cue: Cue): string[] => [
  ...cueRow(doc, cue),
  cue.osc,
  cue.command,
];

/** The chosen tracks in project order, each with its cues of the chosen types by time. */
export function cuesByTrack(
  doc: ProjectDocument,
  trackIds: readonly string[],
  typeIds: readonly string[],
): { track: Track; cues: Cue[] }[] {
  const tracks = new Set(trackIds);
  const types = new Set(typeIds);
  const typeOrder = new Map(doc.cueTypes.map((type, index) => [type.id, index]));
  return doc.tracks
    .filter((track) => tracks.has(track.id))
    .map((track) => ({
      track,
      cues: doc.cues
        .filter((cue) => cue.trackId === track.id && types.has(cue.typeId))
        .sort(
          (a, b) =>
            a.frame - b.frame || (typeOrder.get(a.typeId) ?? 0) - (typeOrder.get(b.typeId) ?? 0),
        ),
    }));
}

/** The header, then the cues of the chosen tracks and types: track order, then time. */
export function exportRows(
  doc: ProjectDocument,
  trackIds: readonly string[],
  typeIds: readonly string[],
): string[][] {
  const rows = cuesByTrack(doc, trackIds, typeIds).flatMap(({ cues }) =>
    cues.map((cue) => fileRow(doc, cue)),
  );
  return [[...EXPORT_HEADER], ...rows];
}

const NAME_LIMIT = 120;
// Windows keeps these names for devices, with or without an extension: `CON.txt` is `CON`.
const DEVICE_NAME = /^(?:con|prn|aux|nul|com[1-9]|lpt[1-9])$/i;

/**
 * A name a file can have on every system, or `fallback`. The rules are those of `safe_file_stem`
 * in the project crate, applied as repairs; `limit` counts characters.
 */
export function safeFileName(text: string, fallback: string, limit = NAME_LIMIT): string {
  const trim = (name: string) => name.replace(/^[\s.]+|[\s.]+$/g, "");
  const cut = (name: string) => trim([...name].slice(0, limit).join(""));
  // biome-ignore lint/suspicious/noControlCharactersInRegex: control characters are what is replaced
  const replaced = text.replace(/[\\/:*?"<>|\u0000-\u001f\u007f-\u009f]/g, "_");
  const name = cut(trim(replaced));
  if (name === "") return fallback;
  return DEVICE_NAME.test(name.split(".")[0] ?? name) ? cut(`_${name}`) : name;
}

export interface ExportOptions {
  format: "csv" | "tab" | "reaper" | "chamsys" | "grandma3" | "html";
  trackIds: string[];
  typeIds: string[];
  perTrack: boolean;
}

/** A table, or text written as it is with the number of cues it holds. */
export type ExportFile =
  | { fileName: string; table: Table; text?: undefined; warnings?: undefined }
  | { fileName: string; text: string; cues: number; warnings: string[]; table?: undefined };

/** The cues on the chosen tracks of the chosen types. */
export function chosenCues(
  doc: ProjectDocument,
  trackIds: readonly string[],
  typeIds: readonly string[],
): Cue[] {
  const tracks = new Set(trackIds);
  const types = new Set(typeIds);
  return doc.cues.filter((cue) => tracks.has(cue.trackId) && types.has(cue.typeId));
}

/** The files to write; none when no cue is left to write. grandMA3 files are always per track. */
export function exportFiles(
  doc: ProjectDocument,
  options: ExportOptions,
  projectName: string,
  exportedAt = new Date(),
): ExportFile[] {
  const reaper = options.format === "reaper";
  const chamsys = options.format === "chamsys";
  // A Reaper or MagicQ file next to a cue sheet of the same tracks must not take its name.
  const extension =
    options.format === "tab"
      ? ".tsv"
      : reaper
        ? " - Reaper.csv"
        : chamsys
          ? " - MagicQ.csv"
          : ".csv";
  const delimiter = options.format === "tab" ? "tab" : "comma";
  const project = safeFileName(projectName, "Cuebo");
  const make = (fileName: string, rows: string[][]) => ({
    fileName: `${fileName}${extension}`,
    table: { delimiter, rows } as Table,
  });
  const cuesOf = (trackIds: readonly string[]) => chosenCues(doc, trackIds, options.typeIds);
  const rowsOf = (trackIds: readonly string[]) => {
    if (!reaper && !chamsys) return exportRows(doc, trackIds, options.typeIds);
    const cues = cuesOf(trackIds);
    return reaper ? reaperRows(doc, cues) : chamsysRows(doc, cues);
  };

  if (options.format === "grandma3") {
    return doc.tracks.flatMap((track, index) => {
      const cues = options.trackIds.includes(track.id) ? cuesOf([track.id]) : [];
      if (cues.length === 0) return [];
      const name = `${project} - ${safeFileName(track.name, "Track")} - grandMA3 TC${index + 1}.xml`;
      return [{ fileName: name, ...grandma3Xml(doc, index, cues), cues: cues.length }];
    });
  }

  if (options.format === "html") {
    const sheet = (name: string, trackIds: readonly string[]) => {
      const built = cueSheetHtml(doc, trackIds, options.typeIds, projectName, exportedAt);
      return built.cues === 0
        ? []
        : [{ fileName: `${name} - cue sheet.html`, ...built, warnings: [] }];
    };
    if (!options.perTrack) return sheet(project, options.trackIds);
    return doc.tracks.flatMap((track, index) => {
      if (!options.trackIds.includes(track.id)) return [];
      const number = String(index + 1).padStart(2, "0");
      return sheet(`${project} - ${number} ${safeFileName(track.name, "Track")}`, [track.id]);
    });
  }

  if (!options.perTrack) {
    const rows = rowsOf(options.trackIds);
    return rows.length > 1 ? [make(project, rows)] : [];
  }
  const files: ExportFile[] = [];
  doc.tracks.forEach((track, index) => {
    if (!options.trackIds.includes(track.id)) return;
    const rows = rowsOf([track.id]);
    if (rows.length < 2) return;
    const number = String(index + 1).padStart(2, "0");
    files.push(make(`${project} - ${number} ${safeFileName(track.name, "Track")}`, rows));
  });
  return files;
}
