import type { Cue, ProjectDocument, Table } from "../backend/port";
import { formatFade } from "../document/cueText";
import { formatTimecode, timecodeFromFrameNumber, wrapFrame } from "../timecode/timecode";

/** Track, Time (offset added), Cue, Type, Label, Fade, Note. */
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

export const EXPORT_HEADER = ["Track", "Time", "Cue", "Type", "Label", "Fade", "Note"] as const;

/** The header, then the cues of the chosen tracks and types: track order, then time. */
export function exportRows(
  doc: ProjectDocument,
  trackIds: readonly string[],
  typeIds: readonly string[],
): string[][] {
  const tracks = new Set(trackIds);
  const types = new Set(typeIds);
  const typeOrder = new Map(doc.cueTypes.map((type, index) => [type.id, index]));
  const rows: string[][] = [[...EXPORT_HEADER]];
  for (const track of doc.tracks) {
    if (!tracks.has(track.id)) continue;
    doc.cues
      .filter((cue) => cue.trackId === track.id && types.has(cue.typeId))
      .sort(
        (a, b) =>
          a.frame - b.frame || (typeOrder.get(a.typeId) ?? 0) - (typeOrder.get(b.typeId) ?? 0),
      )
      .forEach((cue) => {
        rows.push(cueRow(doc, cue));
      });
  }
  return rows;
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
  format: "csv" | "tab";
  trackIds: string[];
  typeIds: string[];
  perTrack: boolean;
}

/** The files to write; none when no cue is left to write. */
export function exportFiles(
  doc: ProjectDocument,
  options: ExportOptions,
  projectName: string,
): { fileName: string; table: Table }[] {
  const extension = options.format === "csv" ? ".csv" : ".tsv";
  const delimiter = options.format === "csv" ? "comma" : "tab";
  const project = safeFileName(projectName, "Cuebo");
  const make = (fileName: string, rows: string[][]) => ({
    fileName: `${fileName}${extension}`,
    table: { delimiter, rows } as Table,
  });

  if (!options.perTrack) {
    const rows = exportRows(doc, options.trackIds, options.typeIds);
    return rows.length > 1 ? [make(project, rows)] : [];
  }
  const files: { fileName: string; table: Table }[] = [];
  doc.tracks.forEach((track, index) => {
    if (!options.trackIds.includes(track.id)) return;
    const rows = exportRows(doc, [track.id], options.typeIds);
    if (rows.length < 2) return;
    const number = String(index + 1).padStart(2, "0");
    files.push(make(`${project} - ${number} ${safeFileName(track.name, "Track")}`, rows));
  });
  return files;
}
