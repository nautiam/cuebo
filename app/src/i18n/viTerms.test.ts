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

test("the glossary rejects some spellings", () => {
  expect(rejected(read("docs/vi/thuat-ngu.md"))).toEqual(
    expect.arrayContaining(["xóa", "huỷ", "nhấp", "ngõ vào", "tần số mẫu"]),
  );
});

test("Vietnamese text keeps to the glossary", () => {
  const terms = rejected(read("docs/vi/thuat-ngu.md"));
  const texts: [string, string][] = [
    ["vi.json", strings(vi).join("\n")],
    ["docs/vi/huong-dan-su-dung.md", read("docs/vi/huong-dan-su-dung.md")],
    ["README.vi.md", read("README.vi.md")],
  ];
  // Code, file names and the words of other programs are left as they are.
  const prose = (text: string) => text.replace(/`[^`\n]*`/g, "");
  expect(
    texts.flatMap(([file, text]) => found(prose(text), terms).map((term) => `${file}: ${term}`)),
  ).toEqual([]);
});

test("a rejected spelling is found as a word, whatever its capitals", () => {
  expect(found("Xóa track", ["xóa"])).toEqual(["xóa"]);
  expect(found("Xoá track", ["xóa"])).toEqual([]);
  expect(found("nhấp đúp", ["nhấp"])).toEqual(["nhấp"]);
  expect(found("tần số lấy mẫu", ["tần số mẫu"])).toEqual([]);
});
