import { readdirSync, readFileSync } from "node:fs";
import { join, relative, resolve } from "node:path";
import { expect, test } from "vitest";

const SRC = resolve(process.cwd(), "src");

// The other things with a `hidden` (a video slot's `MediaRef`, an import's target and counts),
// by file, so that a new read has to be looked at.
const NOT_TYPES: Record<string, readonly string[]> = {
  "backend/memory.ts": ["ref"],
  "document/tracks.ts": ["keep", "next", "old"],
  "exchange/importMap.ts": ["target", "skipped"],
  "meters/MeterStrip.tsx": ["hold"],
  "meters/useMeters.ts": ["document"],
  "panels/TrackDialog.tsx": ["draft", "old"],
  "panels/MediaSlotRow.tsx": ["media", "draft"],
  "timeline/LineUpLanes.tsx": ["media"],
  "timeline/marquee.tsx": ["element"],
  "video/VideoView.tsx": ["media"],
};

const ACCESS = /([\w$\])]+)\??\.hidden\b|\[["']hidden["']\]/g;
// `{ hidden } = type`, `({ hidden }) =>` and `({ hidden }: CueType)`, over lines too.
const DESTRUCTURE =
  /(?:\b(?:const|let|var)\s+|[(,]\s*)\{[^{}]*\bhidden\b[^{}]*\}\s*(?:=(?![=>])|\)\s*=>|:\s*[\w$])/g;

function withoutComments(source: string): string {
  const blank = (text: string) => text.replace(/[^\n]/g, " ");
  return source.replace(/\/\*[\s\S]*?\*\//g, blank).replace(/(?<![:"'`])\/\/[^\n]*/g, blank);
}

/** Reads of `hidden` that may be a cue type's, as `file:line: text`. */
function typeReads(file: string, source: string): string[] {
  if (file === "document/cueQueries.ts") return [];
  const allowed = new Set(NOT_TYPES[file] ?? []);
  const code = withoutComments(source);
  const lines = source.split("\n");
  const at = (index: number) => {
    const line = code.slice(0, index).split("\n").length;
    return `${file}:${line}: ${lines[line - 1]?.trim()}`;
  };
  const found: string[] = [];
  for (const match of code.matchAll(ACCESS)) {
    if (match[1] !== undefined && allowed.has(match[1])) continue;
    found.push(at(match.index));
  }
  for (const match of code.matchAll(DESTRUCTURE)) found.push(at(match.index));
  return found;
}

function sources(dir: string): string[] {
  return readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) return sources(path);
    const code = /\.tsx?$/.test(entry.name) && !/\.test\.tsx?$/.test(entry.name);
    return code ? [path] : [];
  });
}

test("the check finds a cue type's hidden read, however it is written", () => {
  expect(typeReads("a.ts", "if (type.hidden) return;")).toHaveLength(1);
  expect(typeReads("a.ts", "cueTypes[0]?.hidden")).toHaveLength(1);
  expect(typeReads("a.ts", 'type["hidden"]')).toHaveLength(1);
  expect(typeReads("a.ts", "const { hidden } = type;")).toHaveLength(1);
  expect(typeReads("a.ts", "const {\n  id,\n  hidden,\n} = type;")).toEqual(["a.ts:1: const {"]);
  expect(typeReads("a.ts", "types.filter(({ hidden }) => !hidden)")).toHaveLength(1);
  expect(typeReads("a.ts", "types.map(({ id, hidden: off }: CueType) => off)")).toHaveLength(1);
  // A name passed for a video slot in one file is still caught in another.
  expect(typeReads("a.ts", "next.hidden")).toHaveLength(1);
});

test("the check passes writes, comments and a video slot's hidden", () => {
  expect(typeReads("video/VideoView.tsx", "if (media && !media.hidden) return slot;")).toEqual([]);
  expect(typeReads("a.ts", "list = [...hidden]; // type.hidden")).toEqual([]);
  expect(typeReads("a.ts", "/**\n * `CueType.hidden` in a comment\n */")).toEqual([]);
  expect(typeReads("a.ts", "const type = { ...old, hidden: true };")).toEqual([]);
  expect(typeReads("a.ts", "update(doc, { hidden });")).toEqual([]);
  expect(typeReads("a.ts", "a === { hidden } == b")).toEqual([]);
  expect(typeReads("a.ts", "const target = ok\n  ? { id, hidden: ids }\n  : null;")).toEqual([]);
  expect(typeReads("document/cueQueries.ts", "type.hidden")).toEqual([]);
});

test("only cueQueries.ts reads whether a cue type is hidden", () => {
  const reads = sources(SRC).flatMap((path) =>
    typeReads(relative(SRC, path).replaceAll("\\", "/"), readFileSync(path, "utf8")),
  );
  expect(reads).toEqual([]);
});
