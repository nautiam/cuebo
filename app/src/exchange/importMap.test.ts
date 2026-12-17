import { expect, test } from "vitest";
import type { Cue, CueType, FrameRate } from "../backend/port";
import { newProject } from "../document/defaults";
import { growth } from "../test/scaling";
import { framesPerDay } from "../timecode/timecode";
import {
  applyImport,
  guessMapping,
  type ImportMapping,
  type ImportTarget,
  mapRows,
} from "./importMap";

let n = 0;
const newId = () => `n-${++n}`;
const doc = newProject(() => `t-${++n}`);
const types: CueType[] = doc.cueTypes;
const [lighting, sound] = types as [CueType, CueType];

const target = (over: Partial<ImportTarget> = {}): ImportTarget => ({
  trackId: "track",
  rate: "30",
  offsetFrames: 0,
  maxFrame: null,
  ...over,
});

const mapping = (over: Partial<ImportMapping> = {}): ImportMapping => ({
  header: false,
  columns: { time: 0, label: 1 },
  timeFormat: "timecode",
  typeId: lighting.id,
  ...over,
});

const frames = (rows: string[][], over: Partial<ImportTarget> = {}, map = mapping()) =>
  mapRows(rows, map, target(over), types).cues.map((cue) => cue.frame);

const placed = (over: Partial<Cue> = {}): Cue => ({
  id: "c",
  trackId: "track",
  frame: 0,
  typeId: lighting.id,
  label: "",
  number: null,
  fadeUp: null,
  fadeDown: null,
  fadeToNext: false,
  note: "",
  trigger: null,
  osc: "",
  command: "",
  ...over,
});

test("a header row is recognised and its names are matched", () => {
  const rows = [
    ["Time", "Cue", "Type", "Label", "Fade", "Note"],
    ["00:00:01:00", "1", "Sound", "Go", "2", "n"],
  ];
  expect(guessMapping(rows, "30", lighting.id)).toEqual({
    header: true,
    columns: { time: 0, number: 1, type: 2, label: 3, fade: 4, note: 5 },
    timeFormat: "timecode",
    typeId: lighting.id,
  });
});

test("header names are matched without regard to case, with their other spellings", () => {
  const rows = [["TC", "Cue Name", "Cue ID", "Fade Time", "Info", "Cue Type"], ["00:00:01:00"]];
  expect(guessMapping(rows, "30", lighting.id).columns).toEqual({
    time: 0,
    label: 1,
    number: 2,
    fade: 3,
    note: 4,
    type: 5,
  });
});

test("without a header the time column is the one that reads as time", () => {
  const rows = [
    ["1", "00:00:01:00", "Go"],
    ["2", "00:00:05:10", "Stop"],
  ];
  const guess = guessMapping(rows, "30", lighting.id);
  expect(guess.header).toBe(false);
  expect(guess.columns.time).toBe(1);
  expect(guess.columns.label).toBe(2);
});

test("a first row that reads as no time, over a second row that does, is a header", () => {
  const rows = [
    ["When", "What"],
    ["00:00:01:00", "Go"],
  ];
  const guess = guessMapping(rows, "30", lighting.id);
  expect(guess.header).toBe(true);
  expect(guess.columns.time).toBe(0);
});

test("a first row with a time is a cue even when one of its cells is a column name", () => {
  for (const name of ["Start", "Cue", "Name", "Note", "Label", "Time"]) {
    const guess = guessMapping(
      [
        ["00:00:01:00", name],
        ["00:00:02:00", "Go"],
      ],
      "30",
      lighting.id,
    );
    expect(guess.header, name).toBe(false);
    expect(guess.columns.time, name).toBe(0);
    expect(guess.columns.label, name).toBe(1);
  }
  // Seconds count as a time too.
  expect(
    guessMapping(
      [
        ["12.5", "Start"],
        ["14", "x"],
      ],
      "30",
      lighting.id,
    ).header,
  ).toBe(false);
  // A row of names is still a header.
  expect(
    guessMapping(
      [
        ["Time", "Start"],
        ["00:00:01:00", "Go"],
      ],
      "30",
      lighting.id,
    ).header,
  ).toBe(true);
});

test("seconds are told apart from timecode", () => {
  expect(guessMapping([["12.5", "a"]], "30", lighting.id).timeFormat).toBe("seconds");
  expect(guessMapping([["12,5", "a"]], "30", lighting.id).timeFormat).toBe("seconds");
  expect(guessMapping([["00:00:12:15", "a"]], "30", lighting.id).timeFormat).toBe("timecode");
});

test("timecode in the file includes the track's offset", () => {
  const offsetFrames = 3600 * 30;
  expect(frames([["01:00:02:00", "a"]], { offsetFrames })).toEqual([60]);
});

test("timecode wraps past midnight with the offset", () => {
  const offsetFrames = (23 * 3600 + 59 * 60 + 50) * 30;
  expect(frames([["00:00:05:00", "a"]], { offsetFrames })).toEqual([450]);
});

test("seconds count from the start of the track", () => {
  const seconds = mapping({ timeFormat: "seconds" });
  expect(frames([["2.5", "a"]], { offsetFrames: 99999 }, seconds)).toEqual([75]);
  expect(frames([["2,5", "a"]], {}, seconds)).toEqual([75]);
  expect(frames([["1.0", "a"]], { rate: "29.97" }, seconds)).toEqual([30]);
});

test("rows outside the track are counted, not imported", () => {
  const rows = [
    ["00:59:59:29", "before"],
    ["01:00:01:00", "in"],
    ["01:00:10:00", "after"],
  ];
  const result = mapRows(
    rows,
    mapping(),
    target({ offsetFrames: 3600 * 30, maxFrame: 150 }),
    types,
  );
  expect(result.cues.map((cue) => cue.label)).toEqual(["in"]);
  expect(result.skipped.outside).toBe(2);
});

test("without a known length nothing is outside at the end", () => {
  const result = mapRows([["10:00:00:00", "late"]], mapping(), target(), types);
  expect(result.cues).toHaveLength(1);
  expect(result.skipped.outside).toBe(0);
});

test("without a known length a time before the offset is still outside", () => {
  const result = mapRows(
    [["00:00:00:00", "before"]],
    mapping(),
    target({ offsetFrames: 3600 * 30 }),
    types,
  );
  expect(result.cues).toHaveLength(0);
  expect(result.skipped.outside).toBe(1);
});

test("a cue at 00:00:00:00 comes in on frame 0", () => {
  expect(frames([["00:00:00:00", "a"]])).toEqual([0]);
});

test("rows whose time cannot be read are counted", () => {
  const rows = [
    ["", "a"],
    ["abc", "b"],
    ["25:00:00:00", "c"],
    ["00:01:00:00", "d"],
    ["00:00:01:00", "e"],
  ];
  const bad = mapRows(rows, mapping(), target({ rate: "29.97" }), types);
  expect(bad.skipped.unreadable).toBe(4);
  expect(bad.cues.map((cue) => cue.label)).toEqual(["e"]);
});

test("blank rows are neither imported nor counted", () => {
  const result = mapRows(
    [["", ""], ["  ", ""], [], ["00:00:01:00", "a"]],
    mapping(),
    target(),
    types,
  );
  expect(result.cues).toHaveLength(1);
  expect(result.skipped).toMatchObject({ unreadable: 0, outside: 0 });
});

test("cells are trimmed", () => {
  const [cue] = mapRows(
    [["  00:00:01:00 ", "  Go \u00a0"]],
    mapping({ columns: { time: 0, label: 1 } }),
    target(),
    types,
  ).cues;
  expect(cue).toMatchObject({ frame: 30, label: "Go" });
});

test("a bad number or fade leaves that field empty and keeps the row", () => {
  const map = mapping({ columns: { time: 0, number: 1, fade: 2, label: 3 } });
  const result = mapRows(
    [
      ["00:00:01:00", "x", "soon", "a"],
      ["00:00:02:00", "12.5", "1/2", "b"],
      ["00:00:03:00", "7", "+", "c"],
    ],
    map,
    target(),
    types,
  );
  expect(result.cues.map((cue) => [cue.number, cue.fadeUp, cue.fadeDown, cue.fadeToNext])).toEqual([
    [null, null, null, false],
    ["12.5", 1, 2, false],
    ["7", null, null, true],
  ]);
});

test("a type column picks the type by name and lists the new names once", () => {
  const map = mapping({ columns: { time: 0, type: 1, label: 2 } });
  const result = mapRows(
    [
      ["00:00:01:00", "lighting", "a"],
      ["00:00:02:00", "Lasers", "b"],
      ["00:00:03:00", "lasers", "c"],
    ],
    map,
    target(),
    types,
  );
  expect(result.newTypes).toEqual(["Lasers"]);
  expect(result.cues.map((cue) => cue.typeName)).toEqual(["Lighting", "Lasers", "Lasers"]);
});

test("an empty type cell falls back to the chosen type", () => {
  const map = mapping({ columns: { time: 0, type: 1 }, typeId: sound.id });
  const result = mapRows(
    [
      ["00:00:01:00", ""],
      ["00:00:02:00", "  "],
    ],
    map,
    target(),
    types,
  );
  expect(result.cues.map((cue) => cue.typeName)).toEqual([null, null]);
  expect(result.newTypes).toEqual([]);
});

test("a type name the project would refuse falls back to the chosen type", () => {
  const map = mapping({ columns: { time: 0, type: 1 } });
  const result = mapRows([["00:00:01:00", "x".repeat(41)]], map, target(), types);
  expect(result.cues.map((cue) => cue.typeName)).toEqual([null]);
  expect(result.newTypes).toEqual([]);
});

test("a file cannot add more than 32 new types; the rest use the chosen type", () => {
  const map = mapping({ columns: { time: 0, type: 1 } });
  const rows = Array.from({ length: 40 }, (_, i) => [
    `00:00:${String(i).padStart(2, "0")}:00`,
    `T${i}`,
  ]);
  const result = mapRows(rows, map, target(), types);
  expect(result.newTypes).toHaveLength(32);
  expect(result.cues.filter((cue) => cue.typeName === null)).toHaveLength(8);
});

test("a row shorter than the mapping is read with empty cells", () => {
  const map = mapping({ columns: { time: 0, label: 1, note: 4 } });
  const result = mapRows([["00:00:01:00"]], map, target(), types);
  expect(result.cues).toMatchObject([{ frame: 30, label: "", note: "" }]);
});

test("rows of a locked type are left out and counted", () => {
  const locked = types.map((type) => (type.id === sound.id ? { ...type, locked: true } : type));
  const map = mapping({ columns: { time: 0, type: 1 } });
  const result = mapRows(
    [
      ["00:00:01:00", "Sound"],
      ["00:00:02:00", "Lighting"],
    ],
    map,
    target(),
    locked,
  );
  expect(result.cues).toHaveLength(1);
  expect(result.skipped.locked).toBe(1);
  const byDefault = mapRows([["00:00:01:00", ""]], { ...map, typeId: sound.id }, target(), locked);
  expect(byDefault.skipped.locked).toBe(1);
});

test("rows of a hidden type, or of a type outside solo, are left out and counted", () => {
  const hidden = types.map((type) => (type.id === sound.id ? { ...type, hidden: true } : type));
  const map = mapping({ columns: { time: 0, type: 1 } });
  const rows = [
    ["00:00:01:00", "Sound"],
    ["00:00:02:00", "Lighting"],
  ];
  const result = mapRows(rows, map, target(), hidden);
  expect(result.skipped.hidden).toBe(1);
  expect(result.cues).toHaveLength(1);
  const solo = mapRows(rows, map, target({ solo: [sound.id] }), types);
  expect(solo.cues.map((cue) => cue.typeName)).toEqual(["Sound"]);
  expect(solo.skipped.hidden).toBe(1);
  const fresh = mapRows([["00:00:01:00", "Lasers"]], map, target({ solo: [sound.id] }), types);
  expect(fresh.cues).toHaveLength(0);
  expect(fresh.newTypes).toEqual([]);
});

test("a second cue of one type on one frame is left out, also against cues already there", () => {
  const map = mapping({ columns: { time: 0, type: 1 } });
  const result = mapRows(
    [
      ["00:00:01:00", "Lighting"],
      ["00:00:01:00", "lighting"],
      ["00:00:01:00", "Sound"],
      ["00:00:02:00", "Lighting"],
      ["00:00:03:00", "Lasers"],
      ["00:00:03:00", "lasers"],
    ],
    map,
    target({ existing: [placed({ frame: 60 })] }),
    types,
  );
  expect(result.cues.map((cue) => [cue.frame, cue.typeName])).toEqual([
    [30, "Lighting"],
    [30, "Sound"],
    [90, "Lasers"],
  ]);
  expect(result.skipped.duplicate).toBe(3);
});

test("a row that is left out brings no new type", () => {
  const map = mapping({ columns: { time: 0, type: 1 } });
  const result = mapRows([["99:00:00:00", "Lasers"]], map, target(), types);
  expect(result.newTypes).toEqual([]);
});

test("applying an import creates the new types and the cues", () => {
  const map = mapping({ columns: { time: 0, type: 1, label: 2 } });
  const result = mapRows(
    [
      ["00:00:01:00", "Lasers", "a"],
      ["00:00:02:00", "", "b"],
    ],
    map,
    target({ trackId: doc.tracks[0]?.id ?? "track" }),
    types,
  );
  const withTrack = { ...doc, tracks: [{ ...newProjectTrack() }] };
  const applied = applyImport(withTrack, result, map, newId);
  expect(applied.ids).toHaveLength(2);
  const lasers = applied.doc.cueTypes.find((type) => type.name === "Lasers");
  expect(lasers).toBeDefined();
  expect(applied.doc.cues.map((cue) => [cue.label, cue.typeId])).toEqual([
    ["a", lasers?.id],
    ["b", lighting.id],
  ]);
  expect(applied.doc.cueTypes).toHaveLength(types.length + 1);
});

function newProjectTrack() {
  return {
    id: "track",
    name: "T",
    color: "#112233",
    media: { main: null, aux1: null, aux2: null },
    frameRate: "30" as FrameRate,
    offsetFrames: 0,
    preRollSeconds: 0,
    endOfTrack: null,
    ltcChannels: [] as number[],
  };
}

function timeRows(count: number): string[][] {
  return Array.from({ length: count }, (_, i) => {
    const f = i * 7;
    const tc = [Math.floor(f / 108000), Math.floor(f / 1800) % 60, Math.floor(f / 30) % 60, f % 30];
    return [tc.map((v) => String(v).padStart(2, "0")).join(":"), `cue ${i}`, String(i % 1000)];
  });
}

test("50 000 rows map, and the time grows in step with the rows, not with their square", () => {
  const map = mapping({ columns: { time: 0, label: 1, number: 2 } });
  const rows = timeRows(50000);
  const result = mapRows(rows, map, target({ offsetFrames: 0 }), types);
  expect(result.cues.length + result.skipped.outside + result.skipped.unreadable).toBe(50000);
  expect(framesPerDay("30")).toBeGreaterThan(0);
  // About 1 for linear work, about 10 for quadratic work.
  const grew = growth(
    (count) => {
      const some = timeRows(count);
      return () => void mapRows(some, map, target({ offsetFrames: 0 }), types);
    },
    5000,
    50000,
  );
  expect(grew).toBeLessThan(5);
});

test("the OSC and COMMAND columns are matched by name, in any case", () => {
  const rows = [
    ["time", "osc", "COMMAND", "Label"],
    ["00:00:01:00", "/a 1", "go 5", "x"],
  ];
  expect(guessMapping(rows, "30", lighting.id).columns).toEqual({
    time: 0,
    osc: 1,
    command: 2,
    label: 3,
  });
});

test("the OSC and COMMAND of a row are kept as they were written, spaces included", () => {
  const rows = [
    ["Time", "Label", "OSC", "COMMAND"],
    ["00:00:01:00", "a", ' /go "x, y" ', " go 5 "],
    ["00:00:02:00", "b", "", ""],
  ];
  const map = guessMapping(rows, "30", lighting.id);
  const result = mapRows(rows, map, target(), types);
  expect(result.cues.map((cue) => [cue.osc, cue.command])).toEqual([
    [' /go "x, y" ', " go 5 "],
    ["", ""],
  ]);
  const withTrack = { ...doc, tracks: [newProjectTrack()] };
  const applied = applyImport(withTrack, result, map, newId);
  expect(applied.doc.cues.map((cue) => [cue.osc, cue.command])).toEqual([
    [' /go "x, y" ', " go 5 "],
    ["", ""],
  ]);
});

test("a file without those columns gives cues without OSC", () => {
  const rows = [
    ["Time", "Label"],
    ["00:00:01:00", "a"],
  ];
  const map = guessMapping(rows, "30", lighting.id);
  const result = mapRows(rows, map, target(), types);
  expect(result.cues.map((cue) => [cue.osc ?? "", cue.command ?? ""])).toEqual([["", ""]]);
});

test("a text of more than 512 characters in those columns is left out, the cue is not", () => {
  const rows = [
    ["Time", "Label", "OSC", "COMMAND"],
    ["00:00:01:00", "a", `/a ${"x".repeat(600)}`, "y".repeat(513)],
  ];
  const map = guessMapping(rows, "30", lighting.id);
  const result = mapRows(rows, map, target(), types);
  expect(result.cues).toHaveLength(1);
  expect([result.cues[0]?.osc, result.cues[0]?.command]).toEqual(["", ""]);
});
