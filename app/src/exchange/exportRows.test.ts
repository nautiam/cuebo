import { expect, test } from "vitest";
import { MemoryBackend } from "../backend/memory";
import type { Cue, ProjectDocument, Table } from "../backend/port";
import { sampleProject } from "../test/app";
import { cueOf } from "../test/cues";
import { frameNumberFromTimecode } from "../timecode/timecode";
import { CHAMSYS_HEADER } from "./chamsys";
import { EXPORT_HEADER, exportFiles, exportRows, safeFileName } from "./exportRows";
import { guessMapping, mapRows } from "./importMap";

function build(names: string[], cues: (doc: ProjectDocument) => Cue[]): ProjectDocument {
  const base = sampleProject(names.map((_, i) => `/m/${i}.wav`));
  const tracks = base.tracks.map((track, i) => ({ ...track, name: names[i] ?? track.name }));
  const doc = { ...base, tracks };
  return { ...doc, cues: cues(doc) };
}

const ids = (doc: ProjectDocument) => doc.tracks.map((track) => track.id);
const types = (doc: ProjectDocument) => doc.cueTypes.map((type) => type.id);
const all = (
  doc: ProjectDocument,
  perTrack: boolean,
  format: "csv" | "tab" | "chamsys" = "csv",
) => ({
  format,
  trackIds: ids(doc),
  typeIds: types(doc),
  perTrack,
});

test("the first row is the header", () => {
  const doc = build(["A"], () => []);
  expect(exportRows(doc, ids(doc), types(doc))).toEqual([[...EXPORT_HEADER]]);
  expect(EXPORT_HEADER).toEqual([
    "Track",
    "Time",
    "Cue",
    "Type",
    "Label",
    "Fade",
    "Note",
    "OSC",
    "COMMAND",
  ]);
});

test("rows carry track name, offset timecode, number, type, label, fade text and note", () => {
  const doc = build(["Mở màn"], (d) => [
    cueOf(d, "a", 60, 0, {
      label: "Đèn mở màn",
      number: "1",
      fadeUp: 1,
      fadeDown: 2,
      note: "check",
      osc: '/cue/1/start "x, y"',
      command: "go 5",
    }),
  ]);
  const [track] = doc.tracks;
  if (track) track.offsetFrames = 3600 * 30;
  expect(exportRows(doc, ids(doc), types(doc))[1]).toEqual([
    "Mở màn",
    "01:00:02:00",
    "1",
    "Lighting",
    "Đèn mở màn",
    "1/2",
    "check",
    '/cue/1/start "x, y"',
    "go 5",
  ]);
});

test("only the chosen tracks and types are written, hidden types included when chosen", () => {
  const doc = build(["A", "B"], (d) => [
    cueOf(d, "a", 30, 0, { label: "light" }, 0),
    cueOf(d, "b", 40, 1, { label: "sound" }, 0),
    cueOf(d, "c", 50, 1, { label: "other track" }, 1),
  ]);
  const hidden = {
    ...doc,
    cueTypes: doc.cueTypes.map((type, i) => (i === 1 ? { ...type, hidden: true } : type)),
  };
  const [, soundId] = types(hidden);
  const rows = exportRows(hidden, [hidden.tracks[0]?.id ?? ""], [soundId ?? ""]);
  expect(rows.slice(1).map((row) => row[4])).toEqual(["sound"]);
});

test("rows follow the order of the tracks, then time, whatever order the ids come in", () => {
  const doc = build(["A", "B"], (d) => [
    cueOf(d, "late", 90, 0, { label: "late" }, 0),
    cueOf(d, "b", 10, 0, { label: "b" }, 1),
    cueOf(d, "early", 30, 0, { label: "early" }, 0),
  ]);
  const rows = exportRows(doc, [...ids(doc)].reverse(), types(doc));
  expect(rows.slice(1).map((row) => row[4])).toEqual(["early", "late", "b"]);
});

test("a track without cues of the chosen types writes no rows", () => {
  const doc = build(["A", "B"], (d) => [cueOf(d, "a", 30, 0, {}, 0)]);
  expect(exportRows(doc, [doc.tracks[1]?.id ?? ""], types(doc))).toHaveLength(1);
  const files = exportFiles(doc, all(doc, true), "Show");
  expect(files.map((file) => file.fileName)).toEqual(["Show - 01 A.csv"]);
});

test("one file is named after the project and uses the extension of its format", () => {
  const doc = build(["A", "B"], (d) => [cueOf(d, "a", 30, 0, {}, 0), cueOf(d, "b", 30, 0, {}, 1)]);
  const [csv] = exportFiles(doc, all(doc, false), "Show");
  expect(csv?.fileName).toBe("Show.csv");
  expect(csv?.table?.delimiter).toBe("comma");
  expect(csv?.table?.rows).toHaveLength(3);
  const [tab] = exportFiles(doc, all(doc, false, "tab"), "Show");
  expect(tab?.fileName).toBe("Show.tsv");
  expect(tab?.table?.delimiter).toBe("tab");
});

test("no file is written when no row is left", () => {
  const doc = build(["A"], () => []);
  expect(exportFiles(doc, all(doc, false), "Show")).toEqual([]);
  expect(exportFiles(doc, all(doc, true), "Show")).toEqual([]);
});

test("per-track files are numbered by track position and named safely", () => {
  const doc = build(["One", "Two", "A/B: C?"], (d) =>
    [0, 1, 2].map((track) => cueOf(d, `c${track}`, 30, 0, {}, track)),
  );
  const names = exportFiles(doc, all(doc, true), "Show").map((file) => file.fileName);
  expect(names).toEqual(["Show - 01 One.csv", "Show - 02 Two.csv", "Show - 03 A_B_ C_.csv"]);
  // The number is the track's place in the project, not in the files written.
  const some = exportFiles(doc, { ...all(doc, true), trackIds: [doc.tracks[2]?.id ?? ""] }, "Show");
  expect(some.map((file) => file.fileName)).toEqual(["Show - 03 A_B_ C_.csv"]);
});

test("two tracks whose safe names collide still get different files", () => {
  const doc = build(["A/B", "A:B"], (d) => [
    cueOf(d, "a", 1, 0, {}, 0),
    cueOf(d, "b", 1, 0, {}, 1),
  ]);
  const names = exportFiles(doc, all(doc, true), "Show").map((file) => file.fileName);
  expect(names).toEqual(["Show - 01 A_B.csv", "Show - 02 A_B.csv"]);
});

test("the project name is made safe too", () => {
  const doc = build(["A"], (d) => [cueOf(d, "a", 1, 0)]);
  expect(exportFiles(doc, all(doc, false), "My: show?")[0]?.fileName).toBe("My_ show_.csv");
  expect(exportFiles(doc, all(doc, false), " . ")[0]?.fileName).toBe("Cuebo.csv");
});

test("safeFileName replaces what a file name cannot hold", () => {
  expect(safeFileName('a/b\\c:d*e?f"g<h>i|j', "x")).toBe("a_b_c_d_e_f_g_h_i_j");
  expect(safeFileName("a\u0000b\u001fc\u007fd", "x")).toBe("a_b_c_d");
  expect(safeFileName("  .Show. ", "x")).toBe("Show");
});

test("a name of only dots and spaces gives the fallback", () => {
  expect(safeFileName(" . . ", "Fallback")).toBe("Fallback");
  expect(safeFileName("", "Fallback")).toBe("Fallback");
  expect(safeFileName("...", "Fallback")).toBe("Fallback");
});

test("a long name is cut to 120 characters", () => {
  expect(safeFileName("a".repeat(300), "x")).toHaveLength(120);
  // Cut after the replacement, and not left ending in a space or dot.
  expect([...safeFileName(`${"a".repeat(119)} ${"b".repeat(50)}`, "x")].length).toBeLessThanOrEqual(
    120,
  );
  expect(safeFileName(`${"a".repeat(119)} ${"b".repeat(50)}`, "x").endsWith(" ")).toBe(false);
  expect(safeFileName("đ".repeat(200), "x")).toBe("đ".repeat(120));
});

test("the part before the first dot decides whether a name is a device", () => {
  expect(safeFileName("CON.tour", "x")).toBe("_CON.tour");
  expect(safeFileName("nul.a.b", "x")).toBe("_nul.a.b");
  expect(safeFileName("console", "x")).toBe("console");
  expect(safeFileName("a.CON", "x")).toBe("a.CON");
});

test("a limit can be given, and a device prefix stays inside it", () => {
  expect(safeFileName("a".repeat(100), "x", 80)).toHaveLength(80);
  expect([...safeFileName(`CON.${"b".repeat(100)}`, "x", 80)]).toHaveLength(80);
  expect(safeFileName(`CON.${"b".repeat(100)}`, "x", 80).startsWith("_CON.")).toBe(true);
});

test("control characters of the C1 range are replaced too", () => {
  expect(safeFileName("a\u0085b\u009fc", "x")).toBe("a_b_c");
});

test("a name the system reserves is not used as it is", () => {
  expect(safeFileName("CON", "x")).not.toBe("CON");
  expect(safeFileName("com1", "x")).not.toBe("com1");
});

test("cells are written as they are, not changed to keep a spreadsheet from reading a formula", () => {
  const doc = build(["A"], (d) => [cueOf(d, "a", 30, 0, { label: "+1", note: "=SUM(A1)" })]);
  const row = exportRows(doc, ids(doc), types(doc))[1];
  expect([row?.[4], row?.[6]]).toEqual(["+1", "=SUM(A1)"]);
});

const sources = [
  { format: "csv", delimiter: "comma" },
  { format: "tab", delimiter: "tab" },
] as const;

test.each(sources)(
  "what is exported imports back as the same cues ($format)",
  async ({ format, delimiter }) => {
    const doc = build(["Mở màn", "Second"], (d) => [
      cueOf(
        d,
        "a",
        0,
        0,
        { label: 'Đèn "mở", màn', osc: '/a "x, \\"y\\"" 1.5', command: "go, 5" },
        0,
      ),
      cueOf(d, "b", 1799, 1, { label: "Tiếng nổ", number: "12.5", fadeUp: 1, fadeDown: 2 }, 0),
      cueOf(
        d,
        "c",
        2500,
        0,
        { fadeToNext: true, note: "ghi chú, có dấu phẩy", osc: " /spaced ", command: "tab\there" },
        0,
      ),
      cueOf(d, "d", 77, 1, { label: "other track" }, 1),
    ]);
    const [track] = doc.tracks;
    if (!track) throw new Error("no track");
    track.frameRate = "29.97";
    const offset = frameNumberFromTimecode(
      { hours: 1, minutes: 0, seconds: 0, frames: 0 },
      "29.97",
    );
    track.offsetFrames = offset.ok ? offset.value : 0;

    const [file] = exportFiles(
      doc,
      { format, trackIds: [track.id], typeIds: types(doc), perTrack: false },
      "Show",
    );
    expect(file?.table?.delimiter).toBe(delimiter);
    const backend = new MemoryBackend();
    await backend.writeTable("/out/x", file?.table as Table, "replace");
    const read = await backend.readTable("/out/x");

    const mapping = guessMapping(read.rows, "29.97", doc.cueTypes[0]?.id ?? "");
    expect(mapping.header).toBe(true);
    const result = mapRows(
      read.rows,
      mapping,
      { trackId: track.id, rate: "29.97", offsetFrames: track.offsetFrames, maxFrame: null },
      doc.cueTypes,
    );
    expect(result.skipped).toEqual({
      unreadable: 0,
      outside: 0,
      locked: 0,
      hidden: 0,
      duplicate: 0,
    });
    const typeName = (id: string) => doc.cueTypes.find((type) => type.id === id)?.name ?? null;
    expect(
      result.cues.map((cue) => [
        cue.frame,
        cue.typeName,
        cue.label,
        cue.number,
        cue.fadeUp,
        cue.fadeDown,
        cue.fadeToNext,
        cue.note,
        cue.osc,
        cue.command,
      ]),
    ).toEqual(
      doc.cues
        .filter((cue) => cue.trackId === track.id)
        .sort((a, b) => a.frame - b.frame)
        .map((cue) => [
          cue.frame,
          typeName(cue.typeId),
          cue.label,
          cue.number,
          cue.fadeUp,
          cue.fadeDown,
          cue.fadeToNext,
          cue.note,
          cue.osc,
          cue.command,
        ]),
    );
  },
);

test("chamsys files end in MagicQ.csv and use chamsysRows", () => {
  const doc = build(["A", "B"], (d) => [
    cueOf(d, "a", 25, 0, { label: "one" }, 0),
    cueOf(d, "b", 50, 0, { label: "two" }, 1),
  ]);
  const one = exportFiles(doc, { ...all(doc, false), format: "chamsys" }, "Show");
  expect(one.map((file) => file.fileName)).toEqual(["Show - MagicQ.csv"]);
  expect(one[0]?.table?.delimiter).toBe("comma");
  expect(one[0]?.table?.rows[0]).toEqual([...CHAMSYS_HEADER]);
  expect(one[0]?.table?.rows.slice(1).map((row) => row[1])).toEqual(["one", "two"]);
  const each = exportFiles(doc, { ...all(doc, true), format: "chamsys" }, "Show");
  expect(each.map((file) => file.fileName)).toEqual([
    "Show - 01 A - MagicQ.csv",
    "Show - 02 B - MagicQ.csv",
  ]);
  expect(each[1]?.table?.rows[0]).toEqual([...CHAMSYS_HEADER]);
});
