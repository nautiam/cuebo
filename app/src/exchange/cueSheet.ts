import i18n from "i18next";
import type { ProjectDocument } from "../backend/port";
import { rateLabel } from "../timecode/labels";
import { formatTimecode, timecodeFromFrameNumber } from "../timecode/timecode";
import { cueRow, cuesByTrack } from "./exportCues";

const escapeHtml = (text: string) =>
  text
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;")
    .replaceAll("'", "&#39;");

// The colour lands in a style attribute: anything but a hex colour could load from the network.
const HEX = /^#[0-9a-f]{3,8}$/i;

const pad2 = (n: number) => String(n).padStart(2, "0");
const stamp = (date: Date) =>
  `${date.getFullYear()}-${pad2(date.getMonth() + 1)}-${pad2(date.getDate())} ${pad2(date.getHours())}:${pad2(date.getMinutes())}`;

const STYLE = `
@page { size: A4 portrait; margin: 15mm; }
body { font-family: system-ui, sans-serif; font-size: 11pt; line-height: 1.35; color: #000; background: #fff; margin: 0; }
h1 { font-size: 16pt; margin: 0 0 2pt; }
h2 { font-size: 13pt; margin: 0 0 2pt; }
.meta { margin: 0 0 8pt; }
section { margin-top: 14pt; }
section + section { break-before: page; }
table { width: 100%; border-collapse: collapse; }
thead { display: table-header-group; }
tr { break-inside: avoid; }
th, td { border-bottom: 0.5pt solid #000; padding: 3pt 4pt; text-align: left; vertical-align: top; }
th { font-size: 9pt; }
.time { font-variant-numeric: tabular-nums; white-space: nowrap; }
.note { white-space: pre-wrap; }
.label, .note { overflow-wrap: anywhere; }
.swatch { display: inline-block; width: 8pt; height: 8pt; margin-right: 4pt; border: 0.5pt solid #000; print-color-adjust: exact; -webkit-print-color-adjust: exact; }
`;

/** A page of the chosen cues to open in a browser and print: one section per track that has some. */
export function cueSheetHtml(
  doc: ProjectDocument,
  trackIds: readonly string[],
  typeIds: readonly string[],
  projectName: string,
  exportedAt: Date,
): { text: string; cues: number } {
  const t = (key: string) => escapeHtml(i18n.t(key));
  const head = (["time", "number", "type", "label", "fade", "note"] as const)
    .map((column) => `<th>${t(`cueList.columns.${column}`)}</th>`)
    .join("");
  const groups = cuesByTrack(doc, trackIds, typeIds).filter(({ cues }) => cues.length > 0);
  const sections = groups.map(({ track, cues }) => {
    const rows = cues.map((cue) => {
      const [, time, number, typeName, label, fade, note] = cueRow(doc, cue).map(escapeHtml);
      const color = doc.cueTypes.find((type) => type.id === cue.typeId)?.color ?? "";
      const swatch = HEX.test(color)
        ? `<span class="swatch" style="background:${color}"></span>`
        : "";
      return `<tr><td class="time">${time}</td><td>${number}</td><td>${swatch}${typeName}</td><td class="label">${label}</td><td>${fade}</td><td class="note">${note}</td></tr>`;
    });
    const offset = formatTimecode(timecodeFromFrameNumber(track.offsetFrames, track.frameRate));
    return [
      "<section>",
      `<h2>${escapeHtml(track.name)}</h2>`,
      `<p class="meta">${t("trackDialog.frameRate")}: ${rateLabel(track.frameRate)} · ${t("trackDialog.offset")}: ${offset}</p>`,
      `<table><thead><tr>${head}</tr></thead><tbody>`,
      ...rows,
      "</tbody></table>",
      "</section>",
    ].join("\n");
  });
  const name = escapeHtml(projectName);
  const text = [
    "<!DOCTYPE html>",
    `<html lang="${escapeHtml(i18n.language ?? "en")}">`,
    `<head><meta charset="utf-8"><title>${name}</title><style>${STYLE}</style></head>`,
    "<body>",
    `<h1>${name}</h1>`,
    `<p class="meta">${escapeHtml(i18n.t("export.html.exported", { date: stamp(exportedAt) }))}</p>`,
    ...sections,
    "</body>",
    "</html>",
    "",
  ].join("\n");
  return { text, cues: groups.reduce((sum, { cues }) => sum + cues.length, 0) };
}
