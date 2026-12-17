import { readdirSync, readFileSync } from "node:fs";
import { join, relative, resolve } from "node:path";
import { expect, test } from "vitest";

const SRC = resolve(process.cwd(), "src");

// Other things with a `hidden`: a video slot's `MediaRef`, an import's target and its counts.
const NOT_TYPES = new Set(["ref", "media", "draft", "old", "next", "keep", "target", "skipped"]);

/** Reads of `.hidden` that may be a cue type's, as `file:line: text`. */
function typeReads(file: string, source: string): string[] {
  if (file === "document/cueQueries.ts") return [];
  const found: string[] = [];
  source.split("\n").forEach((line, index) => {
    const code = line.replace(/\/\/.*$/, "");
    if (/^\s*(\*|\/\*)/.test(code)) return;
    for (const match of code.matchAll(/([\w$\])]+)\??\.hidden\b|\[["']hidden["']\]/g)) {
      if (match[1] !== undefined && NOT_TYPES.has(match[1])) continue;
      found.push(`${file}:${index + 1}: ${line.trim()}`);
    }
  });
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

test("the check finds a cue type's hidden read, and passes a video slot's", () => {
  expect(typeReads("a.ts", "if (type.hidden) return;")).toHaveLength(1);
  expect(typeReads("a.ts", "cueTypes[0]?.hidden")).toHaveLength(1);
  expect(typeReads("a.ts", 'type["hidden"]')).toHaveLength(1);
  expect(typeReads("a.ts", "media?.hidden && ref.hidden")).toEqual([]);
  expect(typeReads("a.ts", "list = [...hidden]; // type.hidden")).toEqual([]);
  expect(typeReads("a.ts", " * `CueType.hidden` in a comment")).toEqual([]);
  expect(typeReads("document/cueQueries.ts", "type.hidden")).toEqual([]);
});

test("only cueQueries.ts reads whether a cue type is hidden", () => {
  const reads = sources(SRC).flatMap((path) =>
    typeReads(relative(SRC, path).replaceAll("\\", "/"), readFileSync(path, "utf8")),
  );
  expect(reads).toEqual([]);
});
