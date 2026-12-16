// Layout from the measurement on MagicQ 1.9.8.3 (Linux, Demo Mode): a header line that is always
// skipped, then `hh:mm:ss.cc,Name,Comment,Options` with two-digit hundredths of a second.
import { expect, test } from "vitest";
import type { Cue, ProjectDocument } from "../backend/port";
import { sampleProject } from "../test/app";
import { cueOf } from "../test/cues";
import { readFixture } from "../test/fixtures";
import { CHAMSYS_HEADER, chamsysRows, cutUtf8, magicqTime } from "./chamsys";

function build(
  cues: (doc: ProjectDocument) => Cue[],
  tracks = 1,
  rate: "24" | "25" | "29.97" | "30" = "25",
): ProjectDocument {
  const base = sampleProject(Array.from({ length: tracks }, (_, i) => `/m/${i}.wav`));
  const doc = {
    ...base,
    tracks: base.tracks.map((track, i) => ({ ...track, name: `T${i + 1}`, frameRate: rate })),
  };
  return { ...doc, cues: cues(doc) };
}

// As cuebo_exchange writes CSV: a cell is quoted only when it holds a comma, quote or line end.
const csvText = (rows: string[][]) =>
  rows
    .map((row) =>
      row
        .map((cell) => (/[",\r\n]/.test(cell) ? `"${cell.replaceAll('"', '""')}"` : cell))
        .join(","),
    )
    .join("\n")
    .concat("\n");

const bytes = (text: string) => new TextEncoder().encode(text).length;

test("magicq times are hundredths of a second", () => {
  expect(magicqTime(20, "25")).toBe("00:00:00.80");
  expect(magicqTime(1, "30")).toBe("00:00:00.03");
  expect(magicqTime(29, "30")).toBe("00:00:00.96");
  expect(magicqTime(23, "24")).toBe("00:00:00.95");
  expect(magicqTime((3600 + 62) * 25 + 12, "25")).toBe("01:01:02.48");
});

test("drop frame and 24 fps use the timecode label", () => {
  // The label of frame 17982 at 29.97 drop-frame is 00:10:00;00.
  expect(magicqTime(17_982, "29.97")).toBe("00:10:00.00");
  expect(magicqTime(24, "24")).toBe("00:00:01.00");
});

test("times wrap past a day", () => {
  expect(magicqTime(25 * 86_400 + 5, "25")).toBe("00:00:00.20");
});

test("cutUtf8 never splits a character", () => {
  const cut = cutUtf8("12 Điệp khúc", 15);
  expect(cut).toBe("12 Điệp khú");
  expect(bytes(cut)).toBe(15);
  expect(cutUtf8("ABCDEFGHIJKLMNOP", 15)).toBe("ABCDEFGHIJKLMNO");
  expect(cutUtf8("ab👍🏽", 5)).toBe("ab");
  // An é written as e plus a combining accent counts as one two-byte character.
  expect(cutUtf8("e\u0301e\u0301", 3)).toBe("\u00e9");
  expect(cutUtf8("e\u0301", 15)).toBe("\u00e9");
});

const mixed = () =>
  build((d) => [
    cueOf(d, "c", 1562, 0, { label: 'Say "hi"\nnow' }),
    cueOf(d, "a", 0, 0, { number: "1", label: "Mở đầu", note: "Đèn sáng dần" }),
    cueOf(d, "b", 126, 0, { number: "2", label: "Verse, khói" }),
  ]);

function withOffset(doc: ProjectDocument, offsetFrames: number): ProjectDocument {
  return { ...doc, tracks: doc.tracks.map((track) => ({ ...track, offsetFrames })) };
}

test("rows match the MagicQ layout", () => {
  const doc = withOffset(mixed(), 25 * 3600);
  const rows = chamsysRows(doc, doc.cues);
  expect(rows[0]).toEqual([...CHAMSYS_HEADER]);
  expect(rows.slice(1)).toEqual([
    ["01:00:00.00", "1 Mở đầu", "1 Mở đầu / Đèn sáng dần", ""],
    ["01:00:05.04", "2 Verse, khói", "2 Verse, khói", ""],
    ["01:01:02.48", "Say 'hi' now", "Say 'hi' now", ""],
  ]);
  expect(CHAMSYS_HEADER).toEqual(["Timecode", "Name", "Comment", "Options"]);
  expect(CHAMSYS_HEADER[0]?.startsWith("#")).toBe(false);
});

test("the fixture is what chamsysRows writes", () => {
  const doc = withOffset(mixed(), 25 * 3600);
  expect(csvText(chamsysRows(doc, doc.cues))).toBe(readFixture("tables/chamsys-magicq.csv"));
});

test("rows sort by time across tracks", () => {
  // Track 2 starts two seconds in; the two tracks interleave, and ties go by track, then type.
  const doc = build(
    (d) => [
      cueOf(d, "t1-late", 100, 0, { label: "t1 4s" }, 0),
      cueOf(d, "t2-3s", 25, 0, { label: "t2 3s" }, 1),
      cueOf(d, "t2-2s", 0, 1, { label: "t2 2s type1" }, 1),
      cueOf(d, "t1-2s-type1", 50, 1, { label: "t1 2s type1" }, 0),
      cueOf(d, "t1-2s-type0", 50, 0, { label: "t1 2s type0" }, 0),
      cueOf(d, "t1-start", 0, 0, { label: "t1 0s" }, 0),
    ],
    2,
  );
  const [, second] = doc.tracks;
  if (second) second.offsetFrames = 50;
  const rows = chamsysRows(doc, doc.cues).slice(1);
  expect(rows.map((row) => row[1])).toEqual([
    "t1 0s",
    "t1 2s type0",
    "t1 2s type1",
    "t2 2s type1",
    "t2 3s",
    "t1 4s",
  ]);
  expect(rows.map((row) => row[0])).toEqual([
    "00:00:00.00",
    "00:00:02.00",
    "00:00:02.00",
    "00:00:02.00",
    "00:00:03.00",
    "00:00:04.00",
  ]);
});

test("long names keep the full text in the comment", () => {
  const doc = build((d) => [cueOf(d, "a", 0, 0, { number: "12", label: "Điệp khúc thứ hai" })]);
  const [row] = chamsysRows(doc, doc.cues).slice(1);
  expect(row?.[1]).toBe("12 Điệp khú");
  expect(bytes(row?.[1] ?? "")).toBeLessThanOrEqual(15);
  expect(row?.[2]).toBe("12 Điệp khúc thứ hai");
});

test("a comment is cut at 159 bytes", () => {
  const doc = build((d) => [cueOf(d, "a", 0, 0, { label: "x", note: "ạ".repeat(300) })]);
  const [row] = chamsysRows(doc, doc.cues).slice(1);
  const comment = row?.[2] ?? "";
  expect(bytes(comment)).toBeLessThanOrEqual(159);
  expect(bytes(comment)).toBeGreaterThan(156);
  expect(comment.startsWith("x / ạạ")).toBe(true);
  expect(comment.endsWith("ạ")).toBe(true);
  expect(comment).not.toContain("\ufffd");
});

test("text is cleaned: quotes, line breaks and NFC", () => {
  const doc = build((d) => [
    cueOf(d, "a", 0, 0, { label: 'He said "go"\r\nnow', note: 'a\nb "c"' }),
    cueOf(d, "b", 1, 0, { label: "e\u0301" }),
  ]);
  const rows = chamsysRows(doc, doc.cues).slice(1);
  expect(rows[0]?.[1]).toBe("He said 'go' no");
  expect(rows[0]?.[2]).toBe("He said 'go' now / a b 'c'");
  expect(rows[1]?.[1]).toBe("\u00e9");
});

test("an empty name leaves the comment to the note alone", () => {
  const doc = build((d) => [cueOf(d, "a", 0, 0, { note: "only a note" })]);
  expect(chamsysRows(doc, doc.cues)[1]).toEqual(["00:00:00.00", "", "only a note", ""]);
});

test("cues at zero, and offsets that wrap past a day", () => {
  const doc = build((d) => [cueOf(d, "a", 0, 0, { label: "zero" }), cueOf(d, "b", 5, 0)]);
  expect(chamsysRows(doc, doc.cues)[1]?.[0]).toBe("00:00:00.00");
  const late = withOffset(doc, 25 * 86_400 - 2);
  // Two frames before midnight; the cue five frames on is past it, and sorts first.
  expect(
    chamsysRows(late, late.cues)
      .slice(1)
      .map((row) => row[0]),
  ).toEqual(["00:00:00.12", "23:59:59.92"]);
});

test("cues of a missing track are left out", () => {
  const doc = build((d) => [
    cueOf(d, "a", 0, 0, { label: "kept" }),
    { ...cueOf(d, "b", 5, 0, { label: "lost" }), trackId: "gone" },
  ]);
  expect(
    chamsysRows(doc, doc.cues)
      .slice(1)
      .map((row) => row[1]),
  ).toEqual(["kept"]);
});

test("follower times are resolved", () => {
  const doc = build((d) => [
    cueOf(d, "a", 50, 0),
    cueOf(d, "b", 51, 0, { trigger: { kind: "withPrevious", delaySeconds: 1 } }),
  ]);
  expect(
    chamsysRows(doc, doc.cues)
      .slice(1)
      .map((row) => row[0]),
  ).toEqual(["00:00:02.00", "00:00:03.00"]);
});

test("rows sort by the time they write, not by the clock", () => {
  // Track 1 is 29.97 drop-frame, track 2 is 30 fps. A 29.97 DF label at the end of the first minute
  // runs ahead of the clock by up to 0.06 s: frame 1798 is labelled 00:00:59;28, written ".93",
  // although it is at 1798 * 1001 / 30000 = 59.994 s. Frame 1799 at 30 fps is 00:00:59;29, written
  // ".96", at 1799 / 30 = 59.967 s. By the clock the 30 fps cue is first; by the label it is not.
  const doc = build(
    (d) => [
      cueOf(d, "df", 1798, 0, { label: "df" }, 0),
      cueOf(d, "thirty", 1799, 0, { label: "thirty" }, 1),
    ],
    2,
    "30",
  );
  const [first] = doc.tracks;
  if (first) first.frameRate = "29.97";
  const rows = chamsysRows(doc, doc.cues).slice(1);
  expect(rows.map((row) => row[0])).toEqual(["00:00:59.93", "00:00:59.96"]);
  expect(rows.map((row) => row[1])).toEqual(["df", "thirty"]);
});
