// Shape from grandMA3 onPC 2.5.1.1: a file it wrote, and files Cuebo wrote that it took back in.
import { expect, test } from "vitest";
import type { Cue, FrameRate, ProjectDocument } from "../backend/port";
import { sampleProject } from "../test/app";
import { cueOf } from "../test/cues";
import { frameNumberFromTimecode } from "../timecode/timecode";
import { exportFiles } from "./exportRows";
import { grandma3Xml, ma3Time } from "./grandma3";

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

const xml = (doc: ProjectDocument, track = 0) => grandma3Xml(doc, track, doc.cues).text;
const times = (text: string) => [...text.matchAll(/ Time="([^"]*)"/g)].map((m) => m[1]);

test("one track is one timecode, each cue a Goto of its number in sequence 1", () => {
  const doc = build((d) => [
    cueOf(d, "b", 1650, 0, { number: "3.5" }),
    cueOf(d, "a", 125, 0, { number: "1" }),
  ]);
  expect(xml(doc)).toBe(
    [
      '\uFEFF<?xml version="1.0" encoding="UTF-8"?>',
      '<GMA3 DataVersion="2.5.1.1">',
      '    <Timecode Duration="1m16.00" OffsetTCSlot="0.00" LoopCount="0" TCSlot="0" AutoStop="No" SwitchOff="Keep Playbacks" TimeDisplayFormat="10d11h23m45" FrameReadout="25 fps">',
      '        <TrackGroup Play="" Rec="">',
      '            <MarkerTrack Name="Marker"/>',
      '            <Track Name="T1" Target="ShowData.DataPools.Default.Sequences.1" Play="" Rec="">',
      '                <TimeRange Duration="To End" Play="" Rec="">',
      "                    <CmdSubTrack>",
      '                        <CmdEvent Name="Goto" Time="5.000" CueDestination="Cue 1">',
      '                            <RealtimeCmd Type="Key" ExecToken="Goto" ValCueDestination="0.6.0.1000"/>',
      "                        </CmdEvent>",
      '                        <CmdEvent Name="Goto" Time="1m06.000" CueDestination="Cue 3.5">',
      '                            <RealtimeCmd Type="Key" ExecToken="Goto" ValCueDestination="0.6.0.3500"/>',
      "                        </CmdEvent>",
      "                    </CmdSubTrack>",
      "                </TimeRange>",
      "            </Track>",
      "        </TrackGroup>",
      "    </Timecode>",
      "</GMA3>",
      "",
    ].join("\n"),
  );
});

test("two tracks give two files, track n going to sequence n", () => {
  const doc = build(
    (d) => [cueOf(d, "a", 25, 0, { number: "1" }, 0), cueOf(d, "b", 50, 0, { number: "2" }, 1)],
    2,
  );
  const files = exportFiles(
    doc,
    {
      format: "grandma3",
      trackIds: doc.tracks.map((t) => t.id),
      typeIds: doc.cueTypes.map((t) => t.id),
      perTrack: false,
    },
    "Show",
  );
  expect(files.map((file) => file.fileName)).toEqual([
    "Show - T1 - grandMA3 TC1.xml",
    "Show - T2 - grandMA3 TC2.xml",
  ]);
  const [one, two] = files.map((file) => file.text ?? "");
  expect(one).toContain('Target="ShowData.DataPools.Default.Sequences.1"');
  expect(one).toContain('ValCueDestination="0.6.0.1000"');
  expect(two).toContain('Target="ShowData.DataPools.Default.Sequences.2"');
  expect(two).toContain('ValCueDestination="0.6.1.2000"');
  expect(files.map((file) => (file.text === undefined ? 0 : file.cues))).toEqual([1, 1]);
});

test("cue 3.5 goes to 0.6.0.3500, and a cue with no plain number gets the next whole one", () => {
  const doc = build((d) => [
    cueOf(d, "a", 25, 0, { number: "3.5" }),
    cueOf(d, "b", 50, 0, { number: "A" }),
  ]);
  const text = xml(doc);
  expect(text).toContain('CueDestination="Cue 3.5"');
  expect(text).toContain('ValCueDestination="0.6.0.3500"');
  expect(text).toContain('CueDestination="Cue 4"');
  expect(text).toContain('ValCueDestination="0.6.0.4000"');
});

test("a follow cue is at its resolved time", () => {
  const doc = build((d) => [
    cueOf(d, "a", 50, 0, { number: "1" }),
    cueOf(d, "b", 51, 0, { number: "2", trigger: { kind: "withPrevious", delaySeconds: 1 } }),
  ]);
  expect(times(xml(doc))).toEqual(["2.000", "3.000"]);
});

test("times are written as onPC writes them", () => {
  expect(ma3Time(5)).toBe("5.000");
  expect(ma3Time(12.34)).toBe("12.340");
  expect(ma3Time(65.5)).toBe("1m05.500");
  expect(ma3Time(120)).toBe("2m00.000");
  expect(ma3Time(3725.5)).toBe("1h02m05.500");
  expect(ma3Time(0, 2)).toBe("0.00");
  expect(ma3Time(3600, 2)).toBe("1h00m00.00");
  expect(ma3Time(180, 2)).toBe("3m00.00");
});

test("the file starts with a UTF-8 byte order mark and has no Guid", () => {
  const text = xml(build((d) => [cueOf(d, "a", 25, 0, { number: "1" })]));
  expect([...new TextEncoder().encode(text).slice(0, 3)]).toEqual([0xef, 0xbb, 0xbf]);
  expect(text).not.toContain("Guid");
  expect(text).not.toContain("\r");
});

test("the marker track comes before the track", () => {
  const text = xml(build((d) => [cueOf(d, "a", 25, 0, { number: "1" })]));
  expect(text.indexOf("<MarkerTrack")).toBeGreaterThan(0);
  expect(text.indexOf("<MarkerTrack")).toBeLessThan(text.indexOf("<Track "));
});

test("a 29.97 drop-frame track reads 30 fps, with times from its labels", () => {
  // Frame 17982 at 29.97 drop-frame is labelled 00:10:00;00, 599.99 s of real time.
  const doc = build((d) => [cueOf(d, "a", 17_982, 0, { number: "1" })], 1, "29.97");
  const text = xml(doc);
  expect(text).toContain('FrameReadout="30 fps"');
  expect(times(text)).toEqual(["10m00.000"]);
});

test("each rate reads as its whole frames per second", () => {
  for (const rate of ["24", "25", "30"] as const) {
    const doc = build((d) => [cueOf(d, "a", 1, 0, { number: "1" })], 1, rate);
    expect(xml(doc)).toContain(`FrameReadout="${rate} fps"`);
  }
});

test("the offset goes to OffsetTCSlot and times count from it", () => {
  const base = build((d) => [cueOf(d, "a", 125, 0, { number: "1" })]);
  const hour = frameNumberFromTimecode({ hours: 1, minutes: 0, seconds: 0, frames: 0 }, "25");
  const offsetFrames = hour.ok ? hour.value : 0;
  const doc = { ...base, tracks: base.tracks.map((t) => ({ ...t, offsetFrames })) };
  const text = xml(doc);
  expect(text).toContain('OffsetTCSlot="1h00m00.00"');
  expect(times(text)).toEqual(["5.000"]);
  expect(text).toContain('Duration="15.00"');
});

test("the duration is the last event plus 10 s, rounded up to a second", () => {
  const doc = build((d) => [cueOf(d, "a", 25 * 170 + 3, 0, { number: "1" })]);
  expect(xml(doc)).toContain('Duration="3m01.00"');
});

test("events go by time, ties by cue type order", () => {
  const doc = build((d) => [
    cueOf(d, "late", 100, 0, { number: "9" }),
    cueOf(d, "type1", 50, 1, { number: "8" }),
    cueOf(d, "type0", 50, 0, { number: "7" }),
  ]);
  expect([...xml(doc).matchAll(/CueDestination="Cue (\d+)"/g)].map((m) => m[1])).toEqual([
    "7",
    "8",
    "9",
  ]);
});

test('&, < and " in names are escaped', () => {
  const base = build((d) => [cueOf(d, "a", 25, 0, { number: "1" })]);
  const doc = { ...base, tracks: base.tracks.map((t) => ({ ...t, name: 'A & <B> "C"' })) };
  expect(xml(doc)).toContain('<Track Name="A &amp; &lt;B&gt; &quot;C&quot;" Target=');
});

test("a cue's number does not depend on which cue types are exported", () => {
  const doc = build((d) => [cueOf(d, "other", 25, 1, { number: "7" }), cueOf(d, "n", 50, 0)]);
  const only = doc.cues.filter((cue) => cue.typeId === doc.cueTypes[0]?.id);
  expect(grandma3Xml(doc, 0, only).text).toContain('CueDestination="Cue 8"');
  expect(xml(doc)).toContain('CueDestination="Cue 8"');
});

test("a number used twice on a track gives one warning", () => {
  const doc = build((d) => [
    cueOf(d, "a", 25, 0, { number: "5" }),
    cueOf(d, "b", 50, 1, { number: "5" }),
  ]);
  expect(grandma3Xml(doc, 0, doc.cues).warnings).toEqual(["duplicate-number:T1:5"]);
});

test("a cue past midnight is timed from the offset: 23:59:59:00 plus 62 frames is 2.480", () => {
  const base = build((d) => [cueOf(d, "a", 62, 0, { number: "1" })]);
  const at = frameNumberFromTimecode({ hours: 23, minutes: 59, seconds: 59, frames: 0 }, "25");
  const offsetFrames = at.ok ? at.value : 0;
  const doc = { ...base, tracks: base.tracks.map((t) => ({ ...t, offsetFrames })) };
  const text = xml(doc);
  expect(text).toContain('OffsetTCSlot="23h59m59.00"');
  expect(times(text)).toEqual(["2.480"]);
  expect(text).toContain('Duration="13.00"');
});
