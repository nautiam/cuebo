// Files under fixtures/grandma2 were written by grandMA2 onPC 3.9.63.11.
import { expect, test } from "vitest";
import { sampleProject } from "../test/app";
import { cueOf } from "../test/cues";
import { readFixture } from "../test/fixtures";
import { grandma2Xml } from "./grandma2";
import { type Ma2Sequences, readGrandma2, readGrandma2Sequence } from "./grandma2Import";
import { ma3Rows } from "./grandma3Import";

const HEAD =
  '\uFEFF<?xml version="1.0" encoding="utf-8"?>\n<MA xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xmlns="http://schemas.malighting.de/grandma2/xml/MA" major_vers="3" minor_vers="9" stream_vers="63">';

const wrap = (...timecodes: string[]) => `${HEAD}${timecodes.join("")}</MA>`;

const timecode = (name: string, offset: string | null, ...tracks: string[]) =>
  `<Timecode index="0" name="${name}"${offset === null ? "" : ` offset="${offset}"`}>${tracks.join("")}</Timecode>`;

const track = (object: string, ...events: string[]) =>
  `<Track index="0"><Object name="${object}"><No>30</No><No>1</No><No>1</No><No>1</No></Object><SubTrack index="0">${events.join("")}</SubTrack></Track>`;

const event = (time: string, command: string, cue: string | null, step = 1, sequence = 1) =>
  `<Event time="${time}" command="${command}" step="${step}">${
    cue === null ? "" : `<Cue name="${cue}"><No>1</No><No>${sequence}</No><No>${step}</No></Cue>`
  }</Event>`;

function read(text: string, sequences?: Ma2Sequences) {
  const file = readGrandma2(text, sequences && (() => sequences));
  if (!file) throw new Error("not read");
  return file;
}

function first<T>(list: readonly T[]): T {
  const [one] = list;
  if (one === undefined) throw new Error("empty");
  return one;
}

test("the timecode onPC exported: the Gotos come in by the number at the end of the cue name", () => {
  const file = read(readFixture("grandma2/onpc-timecode.xml"));
  expect(file.tracks).toHaveLength(1);
  const only = first(file.tracks);
  expect(only).toMatchObject({ name: "Cuebo track 1 TC: Cuebo track 1 1.1", position: 1 });
  expect(only.byIndex).toBe(0);
  expect(only.skipped).toEqual({ otherToken: 1, noDestination: 0, unreadable: 0 });
  expect(ma3Rows(only, "30")).toEqual([
    ["00:00:05:00", "1", "Mo dau"],
    ["00:01:05:15", "2.5", "Verse 2"],
    ["01:00:00:00", "3", "Điệp khúc"],
  ]);
});

test('what Cuebo wrote, taken in by onPC and exported again: a cue without a name reads as "Cue n"', () => {
  const only = first(read(readFixture("grandma2/cuebo-25fps-roundtrip.xml")).tracks);
  expect(only.name).toBe("Bài 3: Bài 3 1.3");
  expect(ma3Rows(only, "25")).toEqual([
    ["00:00:02:00", "1", "Mở đầu"],
    ["00:00:05:00", "2.5", ""],
    ["00:00:08:00", "4", "Kết"],
  ]);
});

test("the sequence onPC exported again gives each place its number and name", () => {
  const sequences = readGrandma2Sequence(readFixture("grandma2/cuebo-sequence-roundtrip.xml"));
  expect(sequences && [...(sequences.get(3) ?? [])]).toEqual([
    [1, { number: "1", label: "Mở đầu" }],
    [2, { number: "2.5", label: "" }],
    [3, { number: "4", label: "Kết" }],
  ]);
});

test("the frame format is only how onPC shows times: they are thirtieths all the same", () => {
  const file = read(readFixture("grandma2/onpc-timecode-25fps.xml"));
  expect(ma3Rows(first(file.tracks), "25").map((row) => row[0])).toEqual([
    "00:00:05:00",
    "00:01:05:13",
    "01:00:00:00",
  ]);
});

test("a timecode with no track gives no track to import", () => {
  expect(read(readFixture("grandma2/onpc-empty.xml")).tracks).toEqual([]);
});

test("the offset is in thirtieths and times count from it", () => {
  const file = read(wrap(timecode("A", "108000", track("S 1.1", event("150", "Goto", "One 1")))));
  expect(ma3Rows(first(file.tracks), "25")).toEqual([["01:00:05:00", "1", "One"]]);
});

test("recorded on onPC under a 30 min offset, the event time still counts from the offset", () => {
  const only = first(read(readFixture("grandma2/onpc-offset-record.xml")).tracks);
  expect(ma3Rows(only, "30")).toEqual([["00:30:03:17", "2.5", "Verse 2"]]);
});

test("a name that is only a number has no label", () => {
  const file = read(wrap(timecode("A", null, track("S 1.1", event("30", "Goto", "7.25")))));
  expect(first(first(file.tracks).events)).toMatchObject({ number: "7.25", label: "" });
});

test("without a number in the name, the sequence file gives the number and the label", () => {
  const text = wrap(timecode("A", null, track("S 1.1", event("30", "Goto", "Intro", 2))));
  const sequences = readGrandma2Sequence(readFixture("grandma2/onpc-sequence.xml"));
  if (!sequences) throw new Error("not read");
  const only = first(read(text, sequences).tracks);
  expect(first(only.events)).toMatchObject({ number: "2.5", label: "Verse 2" });
  expect(only.byIndex).toBe(0);
});

test("with neither, the cue's place in the sequence stands for its number, and is counted", () => {
  const text = wrap(timecode("A", null, track("S 1.1", event("30", "Goto", "Intro", 2))));
  const only = first(read(text).tracks);
  expect(first(only.events)).toMatchObject({ number: "2", label: "Intro" });
  expect(only.byIndex).toBe(1);
});

test("the sequence file is looked up by the sequence the event names", () => {
  const sequences = new Map([
    [2, new Map([[1, { number: "9", label: "Nine" }]])],
    [4, new Map()],
  ]);
  const text = wrap(
    timecode("A", null, track("S 1.1", event("30", "Goto", "X", 1, 2), event("60", "Goto", "Y"))),
  );
  const only = first(read(text, sequences).tracks);
  expect(only.events.map((e) => e.number)).toEqual(["9", "1"]);
  expect(only.byIndex).toBe(1);
});

test("Go and other commands, events without a cue and unreadable times are left out", () => {
  const text = wrap(
    timecode(
      "A",
      null,
      track(
        "S 1.1",
        event("30", "Go", "One 1"),
        event("30", "Top", null),
        event("60", "Goto", null),
        event("1.5", "Goto", "One 1"),
        event("90", "Goto", "Two 2", 2),
      ),
    ),
  );
  const only = first(read(text).tracks);
  expect(only.skipped).toEqual({ otherToken: 2, noDestination: 1, unreadable: 1 });
  expect(only.events).toEqual([{ seconds: 3, number: "2", label: "Two" }]);
});

test("every track of every timecode is a choice, numbered across the file", () => {
  const text = wrap(
    timecode("A", null, track("S 1.1", event("30", "Goto", "1")), track("S 1.2")),
    timecode("B", null, track("T 1.3", event("30", "Goto", "2"))),
  );
  expect(read(text).tracks.map((t) => [t.name, t.position])).toEqual([
    ["A: S 1.1", 1],
    ["B: T 1.3", 3],
  ]);
});

test("files that are not a grandMA2 timecode are not read", () => {
  expect(readGrandma2("<GMA3/>")).toBeNull();
  expect(readGrandma2("not xml")).toBeNull();
  expect(readGrandma2(readFixture("grandma2/onpc-sequence.xml"))).toBeNull();
  expect(readGrandma2Sequence(readFixture("grandma2/onpc-timecode.xml"))).toBeNull();
});

test("what Cuebo exports reads back to the same cues", () => {
  const base = sampleProject(["/m/0.wav"]);
  const doc = {
    ...base,
    tracks: base.tracks.map((t) => ({ ...t, frameRate: "25" as const })),
  };
  const cues = [
    cueOf(doc, "a", 125, 0, { number: "1", label: "Mở đầu" }),
    cueOf(doc, "b", 1640, 0, { number: "2.5" }),
  ];
  const full = { ...doc, cues };
  const only = first(read(grandma2Xml(full, 0, cues).text).tracks);
  expect(ma3Rows(only, "25")).toEqual([
    ["00:00:05:00", "1", "Mở đầu"],
    ["00:01:05:15", "2.5", ""],
  ]);
});

test("a negative time or offset is unreadable", () => {
  const text = wrap(
    timecode("A", null, track("S 1.1", event("-30", "Goto", "1"), event("30", "Goto", "2"))),
    timecode("B", "-300", track("S 1.2", event("30", "Goto", "3"))),
  );
  const file = read(text);
  expect(file.tracks.map((t) => t.events.map((e) => e.number))).toEqual([["2"]]);
  expect(first(file.tracks).skipped.unreadable).toBe(1);
});

test("a sequence file with one sequence stands for whichever sequence the events name", () => {
  const sequences = readGrandma2Sequence(readFixture("grandma2/onpc-sequence.xml"));
  if (!sequences) throw new Error("not read");
  const text = wrap(timecode("A", null, track("S 1.3", event("30", "Goto", "X", 2, 3))));
  expect(first(first(read(text, sequences).tracks).events)).toMatchObject({ number: "2.5" });
});

test("a label may end in digits: only the last number is the cue's", () => {
  const file = read(wrap(timecode("A", null, track("S 1.1", event("30", "Goto", "Song 2 3")))));
  expect(first(first(file.tracks).events)).toMatchObject({ number: "3", label: "Song 2" });
});

test("a number in the name is read as a number: 2.500 is cue 2.5", () => {
  const file = read(wrap(timecode("A", null, track("S 1.1", event("30", "Goto", "X 2.500")))));
  expect(first(first(file.tracks).events).number).toBe("2.5");
});

test("an event whose sequence cannot be read is unreadable, not sequence 1", () => {
  const broken =
    '<Event time="30" command="Goto" step="1"><Cue name="X"><No>1</No><No>?</No><No>1</No></Cue></Event>';
  const file = read(wrap(timecode("A", null, track("S 1.1", broken, event("60", "Goto", "2")))));
  expect(first(file.tracks).skipped.unreadable).toBe(1);
});

test("a sub_number with a leading zero is thousandths: 050 is 10.05", () => {
  const text = `<?xml version="1.0"?><MA xmlns="http://schemas.malighting.de/grandma2/xml/MA"><Sequ index="0"><Cue index="1"><Number number="10" sub_number="050" /></Cue></Sequ></MA>`;
  expect(readGrandma2Sequence(text)?.get(1)?.get(1)).toEqual({ number: "10.05", label: "" });
});

test("a sequence file counts the events it gave numbers to, and only for its own track", () => {
  const sequences = readGrandma2Sequence(readFixture("grandma2/onpc-sequence.xml"));
  if (!sequences) throw new Error("not read");
  const text = wrap(
    timecode(
      "A",
      null,
      track("S 1.1", event("30", "Goto", "X", 2)),
      track("S 1.2", event("30", "Goto", "Y", 1)),
    ),
  );
  const file = readGrandma2(text, (position) => (position === 1 ? sequences : undefined));
  expect(file?.tracks.map((t) => [t.fromSequence, t.byIndex, first(t.events).number])).toEqual([
    [1, 0, "2.5"],
    [0, 1, "1"],
  ]);
});

test("a cue named with its number needs neither its sequence nor its place", () => {
  const broken =
    '<Event time="30" command="Goto"><Cue name="Verse 2.5"><No>1</No><No>?</No></Cue></Event>';
  const only = first(read(wrap(timecode("A", null, track("S 1.1", broken)))).tracks);
  expect(only.skipped.unreadable).toBe(0);
  expect(first(only.events)).toMatchObject({ number: "2.5", label: "Verse" });
});
