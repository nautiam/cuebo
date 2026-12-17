// The names in braces of an OSC cell, replaced before the cell is read. The rules are
// `placeholderRules` of fixtures/osc-vectors.json, which the Rust tests read too.

import { isSpace } from "./syntax";

export interface PlaceholderCue {
  number: string | null;
  type: string;
  label: string;
  command: string;
  note: string;
  /** From the start of the track's music, not counting its offset. */
  seconds: number;
  /** The time the cue list shows: the track's offset is added. */
  hhmmssff: string;
  fade: number | null;
  outFade: number | null;
}

type Field =
  "number" | "type" | "label" | "command" | "note" | "hhmmssff" | "seconds" | "fade" | "outFade";

const NAMES: Record<string, { numeric: boolean; field: Field }> = {
  cueid: { numeric: false, field: "number" },
  cuetype: { numeric: false, field: "type" },
  cuelabel: { numeric: false, field: "label" },
  command: { numeric: false, field: "command" },
  note: { numeric: false, field: "note" },
  positionhhmmssff: { numeric: false, field: "hhmmssff" },
  positionseconds: { numeric: true, field: "seconds" },
  fade: { numeric: true, field: "fade" },
  outfade: { numeric: true, field: "outFade" },
};

/** A float with 3 decimals at most and at least one: 12 is 12.0, 12.3456 is 12.346. */
export function formatNumber(value: number | null): string {
  if (value === null || !Number.isFinite(value) || value < 0) return "0.0";
  const thousandths = Math.round(value * 1000);
  const whole = Math.floor(thousandths / 1000);
  const fraction = String(thousandths % 1000)
    .padStart(3, "0")
    .replace(/0+$/, "");
  return `${whole}.${fraction === "" ? "0" : fraction}`;
}

const escapeText = (text: string) => text.replace(/\\/g, "\\\\").replace(/"/g, '\\"');
// In an address a text cannot end the word, so its spaces and quotes go.
const forAddress = (text: string) =>
  Array.from(text)
    .map((char) => (isSpace(char) || char === '"' ? "_" : char))
    .join("");

type Place = "start" | "afterName" | "address" | "args";

export function expandPlaceholders(template: string, cue: PlaceholderCue): string {
  const chars = Array.from(template);
  let out = "";
  let place: Place = "start";
  let inQuote = false;
  let i = 0;
  while (i < chars.length) {
    const char = chars[i] as string;
    if (place === "start" || place === "afterName") {
      if (isSpace(char)) {
        out += char;
        i++;
        continue;
      }
      if (place === "start" && char === "[") {
        const close = chars.indexOf("]", i);
        const stop = close < 0 ? chars.length : close + 1;
        out += chars.slice(i, stop).join("");
        i = stop;
        place = "afterName";
        continue;
      }
      place = "address";
      continue;
    }
    if (place === "address") {
      if (isSpace(char)) {
        place = "args";
        continue;
      }
    } else {
      if (inQuote && char === "\\" && i + 1 < chars.length) {
        out += char + chars[i + 1];
        i += 2;
        continue;
      }
      if (char === '"') {
        inQuote = !inQuote;
        out += char;
        i++;
        continue;
      }
    }
    if (char === "{") {
      const found = /^\{([A-Za-z]+)\}/.exec(chars.slice(i).join(""));
      const entry = found ? NAMES[(found[1] as string).toLowerCase()] : undefined;
      if (found && entry) {
        const value = cue[entry.field];
        if (entry.numeric) out += formatNumber(value as number | null);
        else if (place === "address") out += forAddress(String(value ?? ""));
        else if (inQuote) out += escapeText(String(value ?? ""));
        else out += `"${escapeText(String(value ?? ""))}"`;
        i += found[0].length;
        continue;
      }
    }
    out += char;
    i++;
  }
  return out;
}
