import { existsSync, readdirSync, readFileSync } from "node:fs";
import { dirname, relative, resolve } from "node:path";
import { describe, expect, test } from "vitest";

// GitHub turns each heading into an anchor; a link to a heading that is gone, or to one of two
// headings with the same anchor, still renders, so only a check finds it.

const ROOT = resolve(process.cwd(), "..");
const mdIn = (dir: string) =>
  readdirSync(resolve(ROOT, dir))
    .filter((name) => name.endsWith(".md"))
    .map((name) => (dir ? `${dir}/${name}` : name));
const FILES = ["README.md", "README.vi.md", ...mdIn("docs"), ...mdIn("docs/vi")];

const EXPLICIT = /<a\s+(?:id|name)="([^"]+)"/g;

/** As github-slugger does: lower case, punctuation and symbols dropped, spaces to hyphens. */
function slug(heading: string): string {
  return heading
    .normalize("NFC")
    .toLowerCase()
    .replace(/[^\p{L}\p{M}\p{N}\p{Pc} -]/gu, "")
    .replace(/ /g, "-");
}

/** The text GitHub reads in a heading: no markup, a link's text only. */
function headingText(raw: string): string {
  return raw
    .replace(/<[^>]+>/g, "")
    .replace(/!?\[([^\]]*)\]\([^)]*\)/g, "$1")
    .replace(/[*_`]/g, "")
    .trim();
}

/** Lines outside fenced code, with their numbers. */
function proseLines(text: string): [number, string][] {
  const out: [number, string][] = [];
  let fenced = false;
  text.split("\n").forEach((line, index) => {
    if (/^\s*(```|~~~)/.test(line)) fenced = !fenced;
    else if (!fenced) out.push([index + 1, line]);
  });
  return out;
}

interface Heading {
  line: number;
  anchor: string;
  explicit: boolean;
}

function headings(text: string): Heading[] {
  const out: Heading[] = [];
  let previous = "";
  for (const [line, content] of proseLines(text)) {
    const match = /^#{1,6}\s+(.*?)\s*#*\s*$/.exec(content);
    if (match) {
      const explicit = EXPLICIT.test(content) || /^<a\s+(?:id|name)="[^"]+"><\/a>$/.test(previous);
      EXPLICIT.lastIndex = 0;
      out.push({ line, anchor: slug(headingText(match[1] ?? "")), explicit });
    }
    if (content.trim()) previous = content.trim();
  }
  return out;
}

/** Every anchor a file has: its headings numbered as GitHub numbers them, and explicit ones. */
function anchors(text: string): Set<string> {
  const seen = new Map<string, number>();
  const out = new Set<string>();
  for (const { anchor } of headings(text)) {
    const count = seen.get(anchor) ?? 0;
    out.add(count === 0 ? anchor : `${anchor}-${count}`);
    seen.set(anchor, count + 1);
  }
  for (const match of text.matchAll(EXPLICIT)) out.add(match[1] as string);
  return out;
}

const read = (file: string) => readFileSync(resolve(ROOT, file), "utf8");
const anchorsOf = new Map<string, Set<string>>();
const anchorsIn = (file: string) => {
  let found = anchorsOf.get(file);
  if (!found) {
    found = anchors(read(file));
    anchorsOf.set(file, found);
  }
  return found;
};

test("the slug follows GitHub's", () => {
  expect(slug("Settings > OSC")).toBe("settings--osc");
  expect(slug("Show Mode and OSC")).toBe("show-mode-and-osc");
  expect(slug("Đầu ra âm thanh")).toBe("đầu-ra-âm-thanh");
  expect(slug("A–B loop")).toBe("ab-loop");
  expect(slug("Media 2 and Media 3")).toBe("media-2-and-media-3");
  expect([...anchors("# One\n## Two\n## Two\n```\n## Two\n```\n### Two")]).toEqual([
    "one",
    "two",
    "two-1",
    "two-2",
  ]);
});

describe.each(FILES)("%s", (file) => {
  test("no two headings share an anchor", () => {
    const byAnchor = new Map<string, Heading[]>();
    for (const one of headings(read(file))) {
      byAnchor.set(one.anchor, [...(byAnchor.get(one.anchor) ?? []), one]);
    }
    const shared = [...byAnchor.entries()]
      .filter(([, same]) => same.length > 1 && !same.some((one) => one.explicit))
      .map(([anchor, same]) => `#${anchor} at lines ${same.map((one) => one.line).join(", ")}`);
    expect(shared).toEqual([]);
  });

  test("every relative link reaches its file and anchor", () => {
    const broken: string[] = [];
    for (const [line, content] of proseLines(read(file))) {
      // Code spans hold examples, not links.
      const prose = content.replace(/`[^`]*`/g, "");
      for (const match of prose.matchAll(/\]\(([^)\s]+)(?:\s+"[^"]*")?\)/g)) {
        const href = match[1] as string;
        if (/^[a-z][a-z+.-]*:/i.test(href)) continue;
        const [path = "", fragment] = href.split("#", 2);
        const target = path
          ? relative(ROOT, resolve(ROOT, dirname(file), decodeURIComponent(path)))
          : file;
        if (!existsSync(resolve(ROOT, target))) {
          broken.push(`${line}: ${href} (no file)`);
          continue;
        }
        if (fragment === undefined || !target.endsWith(".md")) continue;
        const anchor = decodeURIComponent(fragment).normalize("NFC");
        if (!anchorsIn(target).has(anchor)) broken.push(`${line}: ${href} (no anchor)`);
      }
    }
    expect(broken).toEqual([]);
  });
});
