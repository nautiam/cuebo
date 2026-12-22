// Shape from grandMA2 onPC 3.9.63.11: files it wrote, and files Cuebo wrote that it took back in.
import { expect, test } from "vitest";
import type { Cue, FrameRate, ProjectDocument } from "../backend/port";
import { sampleProject } from "../test/app";
import { cueOf } from "../test/cues";
import { frameNumberFromTimecode, type Timecode } from "../timecode/timecode";
import { exportFiles } from "./exportRows";
import { grandma2Xml } from "./grandma2";

function build(
  cues: (doc: ProjectDocument) => Cue[],
  tracks = 1,
  rate: FrameRate = "25",
): ProjectDocument {
  const base = sampleProject(Array.from({ length: tracks }, (_, i) => `/m/${i}.wav`));
  const doc = {
    ...base,
    tracks: base.tracks.map((track, i) => ({ ...track, name: `T${i + 1}`, frameRate: rate })),
  };
  return { ...doc, cues: cues(doc) };
}

function frameAt(tc: Timecode, rate: FrameRate): number {
  const at = frameNumberFromTimecode(tc, rate);
  if (!at.ok) throw new Error("bad timecode");
  return at.value;
}

const xml = (doc: ProjectDocument, track = 0) => grandma2Xml(doc, track, doc.cues);
const attrs = (text: string, name: string) =>
  [...text.matchAll(new RegExp(` ${name}="([^"]*)"`, "g"))].map((m) => m[1]);

const HEADER = [
  '\uFEFF<?xml version="1.0" encoding="utf-8"?>',
  '<MA xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xmlns="http://schemas.malighting.de/grandma2/xml/MA" xsi:schemaLocation="http://schemas.malighting.de/grandma2/xml/MA http://schemas.malighting.de/grandma2/xml/3.9.63/MA.xsd" major_vers="3" minor_vers="9" stream_vers="63">',
];

test("one track is one timecode, each cue a Goto of its place in sequence 1", () => {
  const doc = build((d) => [
    cueOf(d, "b", 1650, 0, { number: "3.5", label: "Điệp khúc" }),
    cueOf(d, "a", 125, 0, { number: "1" }),
  ]);
  const { text, sequence } = xml(doc);
  expect(text).toBe(
    [
      ...HEADER,
      '\t<Timecode index="0" name="T1" lenght="2280" offset="0" frame_format="25 FPS">',
      '\t\t<Track index="0" active="true" expanded="true">',
      '\t\t\t<Object name="T1 1.1">',
      "\t\t\t\t<No>30</No>",
      "\t\t\t\t<No>1</No>",
      "\t\t\t\t<No>1</No>",
      "\t\t\t\t<No>1</No>",
      "\t\t\t</Object>",
      '\t\t\t<SubTrack index="0">',
      '\t\t\t\t<Event index="0" time="150" command="Goto" pressed="true" step="1">',
      '\t\t\t\t\t<Cue name="Cue 1">',
      "\t\t\t\t\t\t<No>1</No>",
      "\t\t\t\t\t\t<No>1</No>",
      "\t\t\t\t\t\t<No>1</No>",
      "\t\t\t\t\t</Cue>",
      "\t\t\t\t</Event>",
      '\t\t\t\t<Event index="1" time="1980" command="Goto" pressed="true" step="2">',
      '\t\t\t\t\t<Cue name="Điệp khúc 3.5">',
      "\t\t\t\t\t\t<No>1</No>",
      "\t\t\t\t\t\t<No>1</No>",
      "\t\t\t\t\t\t<No>2</No>",
      "\t\t\t\t\t</Cue>",
      "\t\t\t\t</Event>",
      "\t\t\t</SubTrack>",
      "\t\t</Track>",
      "\t</Timecode>",
      "</MA>",
    ].join("\n"),
  );
  expect(sequence).toBe(
    [
      ...HEADER,
      '\t<Sequ index="0" name="T1">',
      '\t\t<Cue xsi:nil="true" />',
      '\t\t<Cue index="1">',
      '\t\t\t<Number number="1" sub_number="0" />',
      '\t\t\t<CuePart index="0" />',
      "\t\t</Cue>",
      '\t\t<Cue index="2">',
      '\t\t\t<Number number="3" sub_number="500" />',
      '\t\t\t<CuePart index="0" name="Điệp khúc" />',
      "\t\t</Cue>",
      "\t</Sequ>",
      "</MA>",
    ].join("\n"),
  );
});

test("the step is the place of the number among the exported numbers, not the time order", () => {
  const doc = build((d) => [
    cueOf(d, "a", 25, 0, { number: "10" }),
    cueOf(d, "b", 50, 0, { number: "2.25" }),
    cueOf(d, "c", 75, 0, { number: "10" }),
    cueOf(d, "d", 100, 0, { number: "7" }),
  ]);
  const { text, sequence, warnings } = xml(doc);
  expect(attrs(text, "step")).toEqual(["3", "1", "3", "2"]);
  expect(attrs(sequence, "number")).toEqual(["2", "7", "10"]);
  expect(attrs(sequence, "sub_number")).toEqual(["250", "0", "0"]);
  expect(warnings).toEqual(["duplicate-number:T1:10"]);
});

test("a cue left out of the export leaves no step for its number", () => {
  const doc = build((d) => [
    cueOf(d, "a", 25, 0, { number: "1" }),
    cueOf(d, "b", 50, 1, { number: "2" }),
    cueOf(d, "c", 75, 0, { number: "3" }),
  ]);
  const cues = doc.cues.filter((cue) => cue.id !== "b");
  const { text, sequence } = grandma2Xml(doc, 0, cues);
  expect(attrs(text, "step")).toEqual(["1", "2"]);
  expect(attrs(sequence, "number")).toEqual(["1", "3"]);
});

test("times are thirtieths of a second from the track's offset, which goes in thirtieths too", () => {
  const doc = build((d) => [cueOf(d, "a", 37, 0, { number: "1" })]);
  const track = doc.tracks[0];
  if (!track) throw new Error("no track");
  const offset = frameAt({ hours: 1, minutes: 0, seconds: 0, frames: 0 }, "25");
  const moved = { ...doc, tracks: [{ ...track, offsetFrames: offset }] };
  const { text } = xml(moved);
  expect(attrs(text, "offset")).toEqual(["108000"]);
  // 37 frames at 25 fps is 1.48 s, 44.4 thirtieths.
  expect(attrs(text, "time")).toEqual(["44"]);
});

test("29.97 drop frame counts by the label, as at 30 fps", () => {
  const doc = build((d) => [cueOf(d, "a", 0, 0, { number: "1" })], 1, "29.97");
  const track = doc.tracks[0];
  if (!track) throw new Error("no track");
  const at = frameAt({ hours: 0, minutes: 1, seconds: 3, frames: 11 }, "29.97");
  const moved = { ...doc, tracks: [{ ...track, offsetFrames: at }] };
  const { text } = xml(moved);
  expect(attrs(text, "offset")).toEqual([String(63 * 30 + 11)]);
  expect(attrs(text, "frame_format")).toEqual(["30 FPS"]);
});

test("a name with markup is escaped and the frame format follows the rate", () => {
  const doc = build((d) => [cueOf(d, "a", 0, 0, { number: "1", label: 'A <"&"> B' })], 1, "24");
  const named = { ...doc, tracks: doc.tracks.map((t) => ({ ...t, name: "R&B" })) };
  const { text } = xml(named);
  expect(text).toContain('<Cue name="A &lt;&quot;&amp;&quot;&gt; B 1">');
  expect(text).toContain('<Object name="R&amp;B 1.1">');
  expect(attrs(text, "frame_format")).toEqual(["24 FPS"]);
});

test("two tracks give two timecode files and two sequence files, track n on executor 1.n", () => {
  const doc = build(
    (d) => [cueOf(d, "a", 25, 0, { number: "1" }, 0), cueOf(d, "b", 50, 0, { number: "2" }, 1)],
    2,
  );
  const files = exportFiles(
    doc,
    {
      format: "grandma2",
      trackIds: doc.tracks.map((t) => t.id),
      typeIds: doc.cueTypes.map((t) => t.id),
      perTrack: false,
    },
    "Show",
  );
  expect(files.map((file) => [file.fileName, file.text === undefined ? null : file.cues])).toEqual([
    ["Show - T1 - grandMA2 TC1.xml", 1],
    ["Show - T1 - grandMA2 Seq1.xml", 0],
    ["Show - T2 - grandMA2 TC2.xml", 1],
    ["Show - T2 - grandMA2 Seq2.xml", 0],
  ]);
  const [, , two, twoSeq] = files.map((file) => file.text ?? "");
  expect(two).toContain('<Object name="T2 1.2">');
  expect(two).toMatch(/<Cue name="Cue 2">\s*<No>1<\/No>\s*<No>2<\/No>\s*<No>1<\/No>/);
  expect(twoSeq).toContain('<Sequ index="1" name="T2">');
});

test("numbers that read the same are one cue of the sequence", () => {
  const doc = build((d) => [
    cueOf(d, "a", 25, 0, { number: "2.5" }),
    cueOf(d, "b", 50, 0, { number: "2.50" }),
    cueOf(d, "c", 75, 0, { number: "3" }),
  ]);
  const { text, sequence, warnings } = xml(doc);
  expect(attrs(text, "step")).toEqual(["1", "1", "2"]);
  expect(attrs(sequence, "number")).toEqual(["2", "3"]);
  expect(warnings).toEqual(["duplicate-number:T1:2.5"]);
});
