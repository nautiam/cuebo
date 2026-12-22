// Files under fixtures/grandma3 were written by grandMA3 onPC 2.5.1.1.
import { expect, test } from "vitest";
import type { Cue, FrameRate, ProjectDocument } from "../backend/port";
import { sampleProject } from "../test/app";
import { cueOf } from "../test/cues";
import { readFixture } from "../test/fixtures";
import { frameNumberFromTimecode } from "../timecode/timecode";
import { grandma3Xml } from "./grandma3";
import { MA3_MAPPING_COLUMNS, type Ma3Track, ma3Rows, readGrandma3 } from "./grandma3Import";
import { type ImportMapping, mapRows } from "./importMap";

const wrap = (tracks: string, version = "2.5.1.1", offset = "") =>
  [
    '\uFEFF<?xml version="1.0" encoding="UTF-8"?>',
    `<GMA3 DataVersion="${version}">`,
    `    <Timecode${offset === "" ? "" : ` OffsetTCSlot="${offset}"`} TCSlot="0" FrameReadout="25 fps">`,
    "        <TrackGroup>",
    '            <MarkerTrack Name="Marker"/>',
    tracks,
    "        </TrackGroup>",
    "    </Timecode>",
    "</GMA3>",
  ].join("\n");

const event = (time: string, token: string, destination: string, value?: string) =>
  `<CmdEvent Name="${token}" Time="${time}" CueDestination="${destination}"><RealtimeCmd Type="Key" ExecToken="${token}"${value === undefined ? "" : ` ValCueDestination="${value}"`}/></CmdEvent>`;

const track = (name: string | null, target: string | null, ...ranges: string[]) =>
  `<Track${name === null ? "" : ` Name="${name}"`}${target === null ? "" : ` Target="${target}"`}>${ranges.join("")}</Track>`;

const range = (start: string | null, ...events: string[]) =>
  `<TimeRange${start === null ? "" : ` Start="${start}"`} Duration="To End"><CmdSubTrack>${events.join("")}</CmdSubTrack></TimeRange>`;

const SEQ = "ShowData.DataPools.Default.Sequences.1";

function first<T>(list: readonly T[]): T {
  const [one] = list;
  if (one === undefined) throw new Error("empty");
  return one;
}

function read(text: string) {
  const file = readGrandma3(text);
  if (!file) throw new Error("not read");
  return file;
}

test("the timecode onPC exported: only the Goto and the Go+ with a cue come in", () => {
  const file = read(readFixture("grandma3/onpc-timecode.xml"));
  expect(file.oldVersion).toBe(false);
  // Track 1 is the empty one onPC makes; track 3 has only a Go+ without a cue.
  expect(file.tracks).toHaveLength(1);
  const only = first(file.tracks);
  expect(only).toMatchObject({ name: "Default", position: 2, goPlus: 1 });
  expect(only.skipped).toEqual({ otherToken: 0, noDestination: 2, unreadable: 0 });
  expect(ma3Rows(only, "25")).toEqual([
    ["01:00:12:09", "3.5", ""],
    ["01:01:05:13", "2", "Điệp khúc"],
  ]);
});

test("Cuebo's own files, as onPC exported them again, read back to the same cues", () => {
  const pal = read(readFixture("grandma3/cuebo-25fps-roundtrip.xml"));
  expect(pal.tracks.map((t) => t.name)).toEqual(["Bài 1"]);
  expect(ma3Rows(first(pal.tracks), "25")).toEqual([
    ["01:00:05:00", "1", ""],
    ["01:00:12:09", "3.5", ""],
    ["01:01:05:13", "4", ""],
    ["01:01:06:01", "5", ""],
  ]);
  const ntsc = read(readFixture("grandma3/cuebo-30fps-roundtrip.xml"));
  expect(ntsc.tracks.map((t) => t.name)).toEqual(["Bài 2"]);
  expect(ma3Rows(first(ntsc.tracks), "30")).toEqual([["00:00:19:29", "1", ""]]);
});

test("an event's time counts from the start of its time range", () => {
  const file = read(
    wrap(
      track(
        "T",
        SEQ,
        range(null, event("5.000", "Goto", "Cue 1", "0.6.0.1000")),
        range("2m00.000", event("1.000", "Goto", "Cue 2", "0.6.0.2000")),
        range("1h00m00.000", event("1m05.520", "Goto", "Cue 3", "0.6.0.3000")),
      ),
    ),
  );
  expect(ma3Rows(first(file.tracks), "25").map((row) => row[0])).toEqual([
    "00:00:05:00",
    "00:02:01:00",
    "01:01:05:13",
  ]);
});

test("the offset of the timecode is added, wrapping past midnight", () => {
  const events = range(null, event("5.000", "Goto", "Cue 1", "0.6.0.1000"));
  const plain = read(wrap(track("T", SEQ, events)));
  expect(ma3Rows(first(plain.tracks), "30")[0]?.[0]).toBe("00:00:05:00");
  const late = read(wrap(track("T", SEQ, events), "2.5.1.1", "23h59m58.00"));
  expect(ma3Rows(first(late.tracks), "30")[0]?.[0]).toBe("00:00:03:00");
});

test("an offset that cannot be read leaves out the events instead of moving them", () => {
  const events = range(null, event("5.000", "Goto", "Cue 1", "0.6.0.1000"));
  expect(read(wrap(track("T", SEQ, events), "2.5.1.1", "01:00:00:00")).tracks).toEqual([]);
});

test("a cue value with spaces around it is still read", () => {
  const file = read(
    wrap(track("T", SEQ, range(null, event("1.000", "Goto", "Cue 4", " 0.6.0.4000 ")))),
  );
  expect(ma3Rows(first(file.tracks), "25")[0]?.[1]).toBe("4");
});

test("times round to the nearest frame of the track they go into", () => {
  const file = read(
    wrap(track("T", SEQ, range(null, event("12.340", "Goto", "Cue 1", "0.6.0.1000")))),
  );
  const rows = (rate: FrameRate) => ma3Rows(first(file.tracks), rate)[0]?.[0];
  expect(rows("24")).toBe("00:00:12:08");
  expect(rows("25")).toBe("00:00:12:09");
  expect(rows("30")).toBe("00:00:12:10");
  expect(rows("29.97")).toBe("00:00:12:10");
});

test("on a drop-frame track a time on a dropped label moves to the next label there is", () => {
  const file = read(
    wrap(
      track(
        "T",
        SEQ,
        range(
          null,
          event("1m00.000", "Goto", "Cue 1", "0.6.0.1000"),
          event("1m00.040", "Goto", "Cue 2", "0.6.0.2000"),
          event("10m00.000", "Goto", "Cue 3", "0.6.0.3000"),
        ),
      ),
    ),
  );
  expect(ma3Rows(first(file.tracks), "29.97").map((row) => row[0])).toEqual([
    "00:01:00:02",
    "00:01:00:02",
    "00:10:00:00",
  ]);
  expect(ma3Rows(first(file.tracks), "30")[0]?.[0]).toBe("00:01:00:00");
});

test("tokens other than Goto and Go+, and events without a cue, are counted and left out", () => {
  const file = read(
    wrap(
      track(
        "T",
        SEQ,
        range(
          null,
          event("1.000", "Goto", "Cue 1", "0.6.0.1000"),
          event("2.000", "Flash", "Cue 2", "0.6.0.2000"),
          event("3.000", "Go-", "Cue 3", "0.6.0.3000"),
          event("4.000", "Goto", "Cue 4"),
          event("5.000", "Go+", "Cue 5", "0.6.0.5000"),
          event("6.000", "Goto", "Cue 6", "0.7.0.6000"),
          event("later", "Goto", "Cue 7", "0.6.0.7000"),
        ),
      ),
    ),
  );
  const only = first(file.tracks);
  expect(only.skipped).toEqual({ otherToken: 2, noDestination: 2, unreadable: 1 });
  expect(only.goPlus).toBe(1);
  expect(ma3Rows(only, "25").map((row) => row[1])).toEqual(["1", "5"]);
});

test("the cue number comes from the cue, its name from the destination when it is not a number", () => {
  const file = read(
    wrap(
      track(
        "T",
        SEQ,
        range(
          null,
          event("1.000", "Goto", "Cue 1.25", "0.6.0.1250"),
          event("2.000", "Goto", "Điệp khúc", "0.6.0.2000"),
          event("3.000", "Goto", "Cue 7", "0.6.4.30000"),
          event("4.000", "Goto", "", "0.6.0.0"),
        ),
      ),
    ),
  );
  expect(ma3Rows(first(file.tracks), "25").map((row) => row.slice(1))).toEqual([
    ["1.25", ""],
    ["2", "Điệp khúc"],
    ["30", ""],
    ["0", ""],
  ]);
});

test("tracks on another target, tracks without a cue and other sub-tracks are left out", () => {
  const goto = event("1.000", "Goto", "Cue 1", "0.6.0.1000");
  const file = read(
    wrap(
      [
        track("Empty", SEQ, `<TimeRange Duration="To End"><CmdSubTrack/></TimeRange>`),
        track("Preset", "ShowData.DataPools.Default.Presets.4.1", range(null, goto)),
        track(
          "Fader",
          SEQ,
          `<TimeRange Duration="To End"><FaderSubTrack>${goto}</FaderSubTrack></TimeRange>`,
        ),
        // onPC keeps the events of a track whose sequence it could not find, without the target.
        track(null, null, range(null, goto)),
        track("Song", SEQ, range(null, goto)),
      ].join(""),
    ),
  );
  expect(file.tracks.map((t) => [t.name, t.position])).toEqual([
    ["", 4],
    ["Song", 5],
  ]);
});

test("every timecode and track group in the file is read, in order", () => {
  const goto = event("1.000", "Goto", "Cue 1", "0.6.0.1000");
  const text = [
    '<?xml version="1.0" encoding="UTF-8"?>',
    '<GMA3 DataVersion="2.5.1.1">',
    `<Timecode><TrackGroup>${track("A", SEQ, range(null, goto))}</TrackGroup><TrackGroup>${track("B", SEQ, range(null, goto))}</TrackGroup></Timecode>`,
    `<Timecode OffsetTCSlot="1h00m00.00"><TrackGroup>${track("C", SEQ, range(null, goto))}</TrackGroup></Timecode>`,
    "</GMA3>",
  ].join("\n");
  const file = read(text);
  expect(file.tracks.map((t) => [t.name, t.position])).toEqual([
    ["A", 1],
    ["B", 2],
    ["C", 3],
  ]);
  expect(ma3Rows(file.tracks[2] as Ma3Track, "25")[0]?.[0]).toBe("01:00:01:00");
});

test("a file from before version 2.0 is read, with a flag to warn", () => {
  const goto = range(null, event("1.000", "Goto", "Cue 1", "0.6.0.1000"));
  expect(read(wrap(track("T", SEQ, goto), "1.9.7.0")).oldVersion).toBe(true);
  expect(read(wrap(track("T", SEQ, goto), "2.0.0.4")).oldVersion).toBe(false);
  expect(read(wrap(track("T", SEQ, goto), "")).oldVersion).toBe(true);
  expect(read(wrap(track("T", SEQ, goto), "2.0.0.4")).tracks).toHaveLength(1);
});

test.each([
  ["broken XML", "<GMA3><Timecode>"],
  ["another program's XML", '<?xml version="1.0"?><Project><Cue/></Project>'],
  ["a grandMA3 sequence", '<GMA3 DataVersion="2.5.1.1"><Sequence Name="S"/></GMA3>'],
  ["not XML at all", "Time,Cue\n00:00:01:00,1"],
])("%s is not a timecode file", (_name, text) => {
  expect(readGrandma3(text)).toBeNull();
});

function build(rate: FrameRate, offsetFrames: number, cues: (doc: ProjectDocument) => Cue[]) {
  const base = sampleProject(["/m/0.wav"]);
  const doc = {
    ...base,
    tracks: base.tracks.map((t) => ({ ...t, name: "Song", frameRate: rate, offsetFrames })),
  };
  return { ...doc, cues: cues(doc) };
}

const frameAt = (text: string, rate: FrameRate) => {
  const [h, m, s, f] = text.split(":").map(Number) as [number, number, number, number];
  const result = frameNumberFromTimecode({ hours: h, minutes: m, seconds: s, frames: f }, rate);
  if (!result.ok) throw new Error(text);
  return result.value;
};

test.each<[FrameRate, string]>([
  ["24", "00:00:00:00"],
  ["25", "01:00:00:00"],
  ["29.97", "00:59:59;28"],
  ["30", "23:59:50:00"],
])("what Cuebo writes at %s fps from %s reads back to the same cues", (rate, start) => {
  const offsetFrames = frameAt(start.replace(";", ":"), rate);
  const doc = build(rate, offsetFrames, (d) => [
    cueOf(d, "a", 0, 0, { number: "1" }),
    cueOf(d, "b", 37, 0, { number: "2.5" }),
    cueOf(d, "c", 1799, 0, { number: "3" }),
    cueOf(d, "d", 18_001, 0, { number: "10.125" }),
  ]);
  const file = read(grandma3Xml(doc, 0, doc.cues).text);
  expect(file.tracks).toHaveLength(1);
  const mapping: ImportMapping = {
    header: false,
    columns: MA3_MAPPING_COLUMNS,
    timeFormat: "timecode",
    typeId: first(doc.cueTypes).id,
  };
  const result = mapRows(
    ma3Rows(first(file.tracks), rate),
    mapping,
    { trackId: first(doc.tracks).id, rate, offsetFrames, maxFrame: null },
    doc.cueTypes,
  );
  expect(result.cues.map((cue) => [cue.frame, cue.number])).toEqual([
    [0, "1"],
    [37, "2.5"],
    [1799, "3"],
    [18_001, "10.125"],
  ]);
});
