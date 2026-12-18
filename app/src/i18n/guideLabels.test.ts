import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { expect, test } from "vitest";
import en from "./en.json";
import vi from "./vi.json";

// A **bold** name in a guide is a button, menu item or field the reader looks for on screen,
// so it must be written as the interface writes it.

type Tree = { [key: string]: string | Tree };

const ROOT = resolve(process.cwd(), "..");
const read = (file: string) => readFileSync(resolve(ROOT, file), "utf8");

function strings(tree: Tree): string[] {
  return Object.values(tree).flatMap((value) =>
    typeof value === "string" ? [value] : strings(value),
  );
}

// The macOS menu bar is in English in both languages, and only the shell writes its titles.
const MENU = [...read("app/src-tauri/src/menu.rs").matchAll(/"([A-Z][^"\\]*)"/g)].map(
  (match) => match[1] as string,
);

const norm = (text: string) =>
  text
    .replace(/\.\.\./g, "…")
    .replace(/\s+/g, " ")
    .trim();

function matcher(labels: string[]): (name: string) => boolean {
  // "{{name}}" alone would match any name.
  const worded = (label: string) => /\p{L}{2}/u.test(label.replace(/\{\{\w+\}\}/g, ""));
  const patterns = labels.flatMap((label) => {
    const plain = norm(label).replace(/:$/, "");
    // "Follow (chỉ theo dõi)" is written **Follow**.
    const short = plain.replace(/ \([^)]*\)$/, "");
    return [...new Set([plain, short])].filter(worded).map((one) => {
      const escaped = one.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
      return new RegExp(`^${escaped.replace(/\\\{\\\{\w+\\\}\\\}/g, ".+")}$`, "i");
    });
  });
  return (name) => patterns.some((pattern) => pattern.test(name));
}

const GLYPHS = new Set(["⋯", "×", "+"]);
const KEY =
  /^((Mod|Ctrl|Cmd|Alt|Shift|Option)\+\S+|[A-Z0-9]|F\d{1,2}|Backspace|Escape|Enter|Tab|Space|Delete|Home|End|[↑↓←→])$/;
// "Mod+X, Mod+C and Mod+V", "↑ and ↓", "1 to 9 and 0".
const KEYS = /^\S+((, | and | to | và | đến )\S+)+$/;

function isKey(part: string): boolean {
  return (
    KEY.test(part) ||
    (KEYS.test(part) && part.split(/, | and | to | và | đến /).every((one) => KEY.test(one)))
  );
}

interface Bold {
  name: string;
  line: number;
  alone: boolean;
}

function bolds(markdown: string): Bold[] {
  const text = markdown
    .replace(/```[\s\S]*?```/g, (block) => block.replace(/[^\n]/g, " "))
    .replace(/`[^`\n]*`/g, (code) => " ".repeat(code.length));
  const found: Bold[] = [];
  for (const match of text.matchAll(/\*\*((?:(?!\*\*)[\s\S])+?)\*\*/g)) {
    const start = match.index ?? 0;
    const lineStart = text.lastIndexOf("\n", start) + 1;
    const lineEnd = text.indexOf("\n", start + match[0].length);
    const line = text.slice(lineStart, lineEnd === -1 ? undefined : lineEnd).trim();
    found.push({
      name: norm(match[1] as string),
      line: text.slice(0, start).split("\n").length,
      alone: line === match[0],
    });
  }
  return found;
}

// Written as the other program, or the system, shows them.
const OTHERS = [
  "Audio MIDI Setup",
  "Create Aggregate Device",
  "Use",
  "Clock Source",
  "Drift Correction",
  "View > Region/Marker Manager",
  "Import",
  "Cue Stack › View TC › Import TC Timings",
  "Make Cues",
  "Make TC Stack",
  "Load Markers",
  "Timecode Frame Type",
  "Open Anyway",
  "About Cuebo",
  "Documents",
  "Linux",
  // The meter's name on the bottom bar, the same in both languages.
  "OUT",
];

// Bold that starts a list item or stresses a word, and names nothing on the screen.
const EN_PHRASES = [
  "microphone",
  "local network",
  "firewall",
  "Next cue and track details",
  "jumps",
  "not supported",
  "every channel is LTC",
  "Later, slot 1 lost while playing will not stop the show",
  "After that",
  "Timecode is the track's offset plus the playhead position",
  "In the pre-roll",
  "10 frames",
  "The address",
  "The arguments",
  "Text",
  "In the address",
  "Numbers",
  "Per track",
  "For the whole project",
  "If a backup cannot be written",
  "A key someone else has",
];

const VI_PHRASES = [
  "micro",
  "mạng cục bộ",
  "Tường lửa",
  "Cue kế và thông tin track",
  "nhảy",
  "rớt rồi trở lại đúng chỗ",
  "không được hỗ trợ",
  "mọi kênh đều là LTC",
  "Về sau, mất khe 1 khi đang phát sẽ không dừng show",
  "Từ đó về sau",
  "Timecode là offset của track cộng với vị trí kim phát",
  "Trong pre-roll",
  "kim thứ hai",
  "10 khung",
  "Địa chỉ",
  "Các tham số",
  "Chữ",
  "Trong địa chỉ",
  "Số",
  "không gì trong dự án đổi được",
  "Theo track",
  "Chung cho cả dự án",
  "Nếu không ghi được bản sao lưu",
  "Phím đang có ở ô khác",
];

/** Where a bold name is neither the interface's words, a heading, nor allowed. */
function unknown(file: string, labels: string[], allowed: string[]): string[] {
  const known = matcher([...labels, ...MENU]);
  const out: string[] = [];
  for (const bold of bolds(read(file))) {
    const name = bold.name.replace(/[:.,]$/, "");
    // Only code inside: `[name]` is written as it is typed, not as a label.
    if (!name || allowed.includes(name)) continue;
    const parts = name.split(/ [>›] /);
    const ok = parts.every((part) => GLYPHS.has(part) || isKey(part) || known(part));
    // A bold line of its own is a small heading, and one that ends in ":", "." or ","
    // starts its paragraph; neither is a name on the screen.
    const heading = bold.alone || name !== bold.name;
    if (!ok && !heading) out.push(`${file}:${bold.line} **${bold.name}**`);
  }
  return out;
}

test("the bold names in the English guide and README are the interface's own", () => {
  const allowed = [...OTHERS, ...EN_PHRASES];
  expect([
    ...unknown("docs/user-guide.md", strings(en), allowed),
    ...unknown("README.md", strings(en), allowed),
  ]).toEqual([]);
});

test("the bold names in the Vietnamese guide and README are the interface's own", () => {
  const allowed = [...OTHERS, ...VI_PHRASES];
  expect([
    ...unknown("docs/vi/huong-dan-su-dung.md", strings(vi), allowed),
    ...unknown("README.vi.md", strings(vi), allowed),
  ]).toEqual([]);
});

test("a bold name that is not on the screen is found", () => {
  const known = matcher(["Add Track", "Slot {{n}} device", "Follow (chỉ theo dõi)"]);
  expect(["Add Track", "add track", "Slot 2 device", "Follow"].every(known)).toBe(true);
  expect(["Add", "Slot device", "Track", "Theo dõi"].some(known)).toBe(false);
  expect(matcher(["{{name}} (hidden)"])("anything")).toBe(false);
});
