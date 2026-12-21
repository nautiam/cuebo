// Source: the Region/Marker Manager window shown in section 9.9, page 180, of "Up and Running:
// A REAPER User Guide v 7.86" (ReaperUserGuide786c.pdf, reaper.fm). The guide says markers are
// imported from .csv but does not give the file's columns, so this layout is inferred from the
// window's columns (#, Name, Start, End, Length; markers M1, M2…; times as m:ss.mmm) and is to
// be checked on a real REAPER before release.
import { expect, test } from "vitest";
import type { Cue, ProjectDocument } from "../backend/port";
import { sampleProject } from "../test/app";
import { cueOf } from "../test/cues";
import { readFixture } from "../test/fixtures";
import { exportFiles } from "./exportRows";
import { REAPER_HEADER, reaperRows } from "./reaper";

function build(cues: (doc: ProjectDocument) => Cue[], tracks = 1): ProjectDocument {
  const base = sampleProject(Array.from({ length: tracks }, (_, i) => `/m/${i}.wav`));
  const doc = {
    ...base,
    tracks: base.tracks.map((track, i) => ({ ...track, name: `T${i + 1}` })),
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

const markers = (doc: ProjectDocument) => reaperRows(doc, doc.cues);

test("rows_match_the_reaper_layout", () => {
  const doc = build((d) => [
    cueOf(d, "d", 135_098, 0, { label: "Blackout" }),
    cueOf(d, "a", 0, 0, { number: "1", label: "Opening" }),
    cueOf(d, "c", 1_875, 1, { number: "12" }),
    cueOf(d, "b", 451, 0, { label: 'Intro, "big" hit' }),
  ]);
  expect(REAPER_HEADER).toEqual(["#", "Name", "Start", "End", "Length"]);
  expect(csvText(markers(doc))).toBe(readFixture("tables/reaper-markers.csv"));
});

test("times_are_from_the_start_of_the_track", () => {
  const doc = build((d) => [cueOf(d, "a", 90, 0)]);
  const [track] = doc.tracks;
  if (track) {
    track.offsetFrames = 3600 * 30;
    track.preRollSeconds = 2;
  }
  expect(markers(doc)[1]?.[2]).toBe("0:03.000");
  const df = build((d) => [cueOf(d, "a", 1_798, 0)]);
  const [dfTrack] = df.tracks;
  if (dfTrack) dfTrack.frameRate = "29.97";
  // 1 798 frames at 30000/1001 per second are 59.993 seconds.
  expect(markers(df)[1]?.[2]).toBe("0:59.993");
});

test("names_join_number_and_label", () => {
  const doc = build((d) => [
    cueOf(d, "a", 0, 0, { number: "12", label: "Intro" }),
    cueOf(d, "b", 1, 0, { label: "Only label" }),
    cueOf(d, "c", 2, 0, { number: "7.5" }),
    cueOf(d, "d", 3, 0),
  ]);
  expect(markers(doc).map((row) => row[1])).toEqual(["Name", "12 Intro", "Only label", "7.5", ""]);
});

test("commas_and_quotes_are_escaped", () => {
  const doc = build((d) => [cueOf(d, "a", 0, 0, { label: 'Say "go", then\r\nwait\nhere' })]);
  const [row] = markers(doc).slice(1);
  // The writer quotes the cell; a line break inside it is turned into a space here.
  expect(row?.[1]).toBe('Say "go", then wait here');
  expect(csvText(markers(doc)).split("\n")[1]).toBe('M1,"Say ""go"", then wait here",0:00.000,,');
});

test("follower_times_are_resolved", () => {
  // Stored before the anchor moved: the follower's own frame is out of date.
  const doc = build((d) => [
    cueOf(d, "a", 60, 0),
    cueOf(d, "b", 61, 0, { trigger: { kind: "withPrevious", delaySeconds: 1 } }),
  ]);
  expect(markers(doc).slice(1)).toEqual([
    ["M1", "", "0:02.000", "", ""],
    ["M2", "", "0:03.000", "", ""],
  ]);
});

test("reaper_files_follow_the_csv_choices", () => {
  const doc = build(
    (d) => [cueOf(d, "a", 30, 0, {}, 0), cueOf(d, "b", 0, 1, {}, 1), cueOf(d, "c", 60, 0, {}, 1)],
    3,
  );
  const options = {
    format: "reaper" as const,
    trackIds: doc.tracks.map((track) => track.id),
    typeIds: doc.cueTypes.map((type) => type.id),
    perTrack: true,
  };
  const files = exportFiles(doc, options, "Show");
  expect(files.map((file) => file.fileName)).toEqual([
    "Show - 01 T1 - Reaper.csv",
    "Show - 02 T2 - Reaper.csv",
  ]);
  expect(files[1]?.table).toEqual({
    delimiter: "comma",
    rows: [[...REAPER_HEADER], ["M1", "", "0:00.000", "", ""], ["M2", "", "0:02.000", "", ""]],
  });
  const lightOnly = { ...options, typeIds: [doc.cueTypes[0]?.id ?? ""], perTrack: false };
  const [one] = exportFiles(doc, lightOnly, "Show");
  expect(one?.fileName).toBe("Show - Reaper.csv");
  expect(one?.table?.rows.slice(1).map((row) => row[2])).toEqual(["0:01.000", "0:02.000"]);
});
