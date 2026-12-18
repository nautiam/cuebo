import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { expect, test } from "vitest";
import vi from "./vi.json";

type Tree = { [key: string]: string | Tree };

const ROOT = resolve(process.cwd(), "..");
const read = (file: string) => readFileSync(resolve(ROOT, file), "utf8");

function strings(tree: Tree): string[] {
  return Object.values(tree).flatMap((value) =>
    typeof value === "string" ? [value] : strings(value),
  );
}

/** The third column of the glossary: the spellings Cuebo does not use. */
function rejected(glossary: string): string[] {
  return glossary
    .split("\n")
    .filter((line) => line.startsWith("|") && !line.startsWith("|---"))
    .slice(1)
    .flatMap((line) => (line.split("|")[3] ?? "").split(","))
    .map((term) => term.trim())
    .filter(Boolean);
}

const word = (term: string) => {
  const escaped = term.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  return new RegExp(`(?<![\\p{L}\\p{N}])${escaped}(?![\\p{L}\\p{N}])`, "iu");
};

function found(text: string, terms: string[]): string[] {
  return terms.filter((term) => word(term).test(text));
}

// The old style marks the first vowel of an open oa, oe or uy; after q the u is a consonant.
const NEW_STYLE = /\p{L}*(?:o[áàảãạéèẻẽẹ]|(?<!q)u[ýỳỷỹỵ])(?![\p{L}\p{N}])/giu;

function newStyle(text: string): string[] {
  return text.normalize("NFC").match(NEW_STYLE) ?? [];
}

const prose = (text: string) => text.replace(/`[^`\n]*`/g, "");

/** The guide, the README and the strings of the app, without code and file names. */
function vietnamese(): [string, string][] {
  return [
    ["vi.json", strings(vi).join("\n")],
    ["docs/vi/huong-dan-su-dung.md", prose(read("docs/vi/huong-dan-su-dung.md"))],
    ["README.vi.md", prose(read("README.vi.md"))],
  ];
}

test("the glossary rejects some spellings", () => {
  expect(rejected(read("docs/vi/thuat-ngu.md"))).toEqual(
    expect.arrayContaining(["xoá", "huỷ", "nhấp", "ngõ vào", "tần số mẫu"]),
  );
});

test("Vietnamese text keeps to the glossary", () => {
  const terms = rejected(read("docs/vi/thuat-ngu.md"));
  expect(
    vietnamese().flatMap(([file, text]) => found(text, terms).map((term) => `${file}: ${term}`)),
  ).toEqual([]);
});

test("Vietnamese text marks the tone the old way", () => {
  const glossary = read("docs/vi/thuat-ngu.md")
    .split("\n")
    .map((line) => (line.startsWith("|") ? line.split("|").slice(0, 3).join("|") : line))
    .join("\n");
  // The table is read: its third column is gone and the rule is still written out.
  expect(glossary).toContain("| delete | xóa");
  expect(glossary).not.toContain("xoá");
  const texts: [string, string][] = [...vietnamese(), ["docs/vi/thuat-ngu.md", prose(glossary)]];
  expect(
    texts.flatMap(([file, text]) => newStyle(text).map((syllable) => `${file}: ${syllable}`)),
  ).toEqual([]);
});

test("the new style is told by the syllable, not by a word list", () => {
  expect(newStyle("Xoá track, khoẻ, tuỳ chọn, thuỷ, hoà")).toEqual([
    "Xoá",
    "khoẻ",
    "tuỳ",
    "thuỷ",
    "hoà",
  ]);
  expect(newStyle("xóa, khỏe, tùy, thủy, hòa, Hóa")).toEqual([]);
  expect(newStyle("hoàng, toán, khuyết, chuyển, ngoài, xoáy, khuỷu")).toEqual([]);
  expect(newStyle("quý, Quỳnh, quả, thuở, thuế")).toEqual([]);
  expect(newStyle("XOÁ, QUÝ, HÒA")).toEqual(["XOÁ"]);
  expect(newStyle("xoá/hủy (tuỳ).")).toEqual(["xoá", "tuỳ"]);
  expect(newStyle("ngoái, loay hoay, khuya, ngoẹo")).toEqual([]);
  // Composed or not, it is the same letter.
  expect(newStyle("xo\u0061\u0301")).toEqual(["xoá"]);
});

test("a rejected spelling is found as a word, whatever its capitals", () => {
  expect(found("Xóa track", ["xóa"])).toEqual(["xóa"]);
  expect(found("Xoá track", ["xóa"])).toEqual([]);
  expect(found("nhấp đúp", ["nhấp"])).toEqual(["nhấp"]);
  expect(found("tần số lấy mẫu", ["tần số mẫu"])).toEqual([]);
});
