import { expect, test } from "vitest";
import type { Cue, FrameRate, ProjectDocument } from "../backend/port";
import { sampleProject } from "../test/app";
import { cueOf } from "../test/cues";
import { eosMessages } from "./eos";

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

const texts = (doc: ProjectDocument) => eosMessages(doc, doc.cues).messages.map((m) => m.text);
const eventTexts = (doc: ProjectDocument) =>
  texts(doc).filter((text) => /^Event \d+ \/ \d+ Cue/.test(text));

test("one event list per track with cues, in track order, set up before its events", () => {
  const doc = build(
    (d) => [
      cueOf(d, "b", 25, 0, { number: "1", label: "Hai" }, 2),
      cueOf(d, "a", 50, 0, { number: "1", label: "Một" }, 0),
    ],
    3,
  );
  expect(eosMessages(doc, doc.cues)).toEqual({
    warnings: [],
    messages: [
      { address: "/eos/newcmd", text: "Delete Event 1 / # #" },
      { address: "/eos/newcmd", text: "Event 1 / #" },
      { address: "/eos/newcmd", text: "Event 1 / SMPTE_Timecode #" },
      { address: "/eos/newcmd", text: "Event 1 / Source 1 #" },
      { address: "/eos/newcmd", text: "Event 1 / External Enable #" },
      { address: "/eos/newcmd", text: "Event 1 / Frame_Rate 25 #" },
      { address: "/eos/set/eventlist/1/label", text: "T1" },
      { address: "/eos/newcmd", text: "Cue 1 / Execute Timecode 1 #" },
      { address: "/eos/newcmd", text: "Event 1 / 1 Cue 1 / 1 Time 00:00:02:00 #" },
      { address: "/eos/set/event/1/1/label", text: "Một" },
      { address: "/eos/newcmd", text: "Delete Event 3 / # #" },
      { address: "/eos/newcmd", text: "Event 3 / #" },
      { address: "/eos/newcmd", text: "Event 3 / SMPTE_Timecode #" },
      { address: "/eos/newcmd", text: "Event 3 / Source 1 #" },
      { address: "/eos/newcmd", text: "Event 3 / External Enable #" },
      { address: "/eos/newcmd", text: "Event 3 / Frame_Rate 25 #" },
      { address: "/eos/set/eventlist/3/label", text: "T3" },
      { address: "/eos/newcmd", text: "Cue 3 / Execute Timecode 3 #" },
      { address: "/eos/newcmd", text: "Event 3 / 1 Cue 3 / 1 Time 00:00:01:00 #" },
      { address: "/eos/set/event/3/1/label", text: "Hai" },
    ],
  });
});

test("a follow cue is one event at its resolved time", () => {
  const doc = build((d) => [
    cueOf(d, "a", 50, 0, { number: "1" }),
    cueOf(d, "b", 51, 0, { number: "2", trigger: { kind: "withPrevious", delaySeconds: 1 } }),
  ]);
  expect(eventTexts(doc)).toEqual([
    "Event 1 / 1 Cue 1 / 1 Time 00:00:02:00 #",
    "Event 1 / 2 Cue 1 / 2 Time 00:00:03:00 #",
  ]);
});

test("events are numbered without gaps by time, ties by cue type order, with the offset added", () => {
  const base = build((d) => [
    cueOf(d, "late", 100, 0, { number: "9" }),
    cueOf(d, "type1", 50, 1, { number: "8" }),
    cueOf(d, "type0", 50, 0, { number: "7" }),
  ]);
  const doc = { ...base, tracks: base.tracks.map((t) => ({ ...t, offsetFrames: 25 })) };
  expect(eventTexts(doc)).toEqual([
    "Event 1 / 1 Cue 1 / 7 Time 00:00:03:00 #",
    "Event 1 / 2 Cue 1 / 8 Time 00:00:03:00 #",
    "Event 1 / 3 Cue 1 / 9 Time 00:00:05:00 #",
  ]);
});

test("cues without a plain Eos number are numbered on from the track's largest, by time", () => {
  const doc = build((d) => [
    cueOf(d, "x", 75, 0, { number: "A1" }),
    cueOf(d, "p", 0, 0, { number: "3.5" }),
    cueOf(d, "n", 25, 0, { label: "no number" }),
    cueOf(d, "q", 50, 0, { number: "2" }),
  ]);
  expect(eventTexts(doc).map((text) => text.split(" Time")[0])).toEqual([
    "Event 1 / 1 Cue 1 / 3.5",
    "Event 1 / 2 Cue 1 / 4",
    "Event 1 / 3 Cue 1 / 2",
    "Event 1 / 4 Cue 1 / 5",
  ]);
  const labels = eosMessages(doc, doc.cues).messages.filter((m) =>
    m.address.startsWith("/eos/set/event/"),
  );
  expect(labels.map((m) => m.text)).toEqual(["3.5", "no number", "2", "A1"]);
});

test("a plain number used twice on a track is sent for both cues, with one warning", () => {
  const doc = build((d) => [
    cueOf(d, "a", 0, 0, { number: "2" }),
    cueOf(d, "b", 25, 1, { number: "2" }),
    cueOf(d, "c", 50, 0, { number: "2" }),
    cueOf(d, "d", 75, 0, { number: "3" }),
  ]);
  const { messages, warnings } = eosMessages(doc, doc.cues);
  expect(messages.filter((m) => m.text.includes("Cue 1 / 2 Time"))).toHaveLength(3);
  expect(warnings).toEqual(["duplicate-number:T1:2"]);
});

test("the frame rate is sent as Frame_Rate, with the underscore", () => {
  for (const rate of ["24", "25", "30"] as const) {
    const doc = build((d) => [cueOf(d, "a", 0, 0)], 1, rate);
    expect(texts(doc)).toContain(`Event 1 / Frame_Rate ${rate} #`);
  }
});

test("a drop-frame track is sent at 30 with its drop-frame labels, and warned about", () => {
  // Frame 1800 is the first frame of minute 1, labelled 00:01:00;02 in drop-frame.
  const doc = build((d) => [cueOf(d, "a", 1800, 0, { number: "1" })], 1, "29.97");
  const { messages, warnings } = eosMessages(doc, doc.cues);
  expect(messages.map((m) => m.text)).toContain("Event 1 / Frame_Rate 30 #");
  expect(messages.map((m) => m.text)).toContain("Event 1 / 1 Cue 1 / 1 Time 00:01:00:02 #");
  expect(warnings).toEqual(["drop-frame:T1"]);
});

test("labels and track names are NFC with line breaks as spaces", () => {
  const decomposed = "Mở đầu".normalize("NFD");
  const base = build((d) => [cueOf(d, "a", 0, 0, { label: `${decomposed}\r\nkhói` })]);
  const doc = {
    ...base,
    tracks: base.tracks.map((t) => ({ ...t, name: "Bài\nmột".normalize("NFD") })),
  };
  const sent = eosMessages(doc, doc.cues).messages;
  expect(sent.find((m) => m.address === "/eos/set/event/1/1/label")?.text).toBe("Mở đầu khói");
  expect(sent.find((m) => m.address === "/eos/set/eventlist/1/label")?.text).toBe("Bài một");
});

test("a control character in a label becomes a space, since OSC strings cannot hold a zero byte", () => {
  const doc = build((d) => [cueOf(d, "a", 0, 0, { label: "a\u0000b\tc" })]);
  const sent = eosMessages(doc, doc.cues).messages;
  expect(sent.find((m) => m.address === "/eos/set/event/1/1/label")?.text).toBe("a b c");
});

test("a cue's number does not depend on which cue types are sent", () => {
  const doc = build((d) => [cueOf(d, "other", 25, 1, { number: "7" }), cueOf(d, "n", 50, 0)]);
  const only = doc.cues.filter((cue) => cue.typeId === doc.cueTypes[0]?.id);
  const event = (cues: Cue[]) =>
    eosMessages(doc, cues).messages.find((m) => m.text.includes("Time 00:00:02:00"))?.text;
  expect(event(only)).toBe("Event 1 / 1 Cue 1 / 8 Time 00:00:02:00 #");
  expect(event(doc.cues)).toBe("Event 1 / 2 Cue 1 / 8 Time 00:00:02:00 #");
});
