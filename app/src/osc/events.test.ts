import { expect, test } from "vitest";
import type { ProjectDocument } from "../backend/port";
import { sampleProject } from "../test/app";
import { cueOf } from "../test/cues";
import { sampleAtFrame } from "../timecode/timecode";
import { oscEvents } from "./events";

function project(more: (doc: ProjectDocument) => ProjectDocument = (doc) => doc): ProjectDocument {
  const base = sampleProject(["/m/a.wav", "/m/b.wav"]);
  const [first, second] = base.tracks;
  const tracks = [
    { ...first, frameRate: "25" as const, offsetFrames: 90000 },
    { ...second, frameRate: "30" as const },
  ];
  return more({ ...base, tracks } as ProjectDocument);
}

const samples = (frame: number) => sampleAtFrame(frame, 48000, "25");
const events = (doc: ProjectDocument, track = 0) =>
  oscEvents(doc, doc.tracks[track]?.id ?? "", samples);

test("a cue with a message is an event at its sample, for the first destination", () => {
  const doc = project((d) => ({ ...d, cues: [cueOf(d, "a", 50, 0, { osc: "/cue/1/start" })] }));
  expect(events(doc)).toEqual([{ sample: 96000, dest: 0, text: "/cue/1/start" }]);
});

test("the type's message is used when the cue has none, and the cue's own wins", () => {
  const doc = project((d) => ({
    ...d,
    cueTypes: d.cueTypes.map((type, index) => (index === 0 ? { ...type, osc: "/type 1" } : type)),
    cues: [
      cueOf(d, "plain", 25),
      cueOf(d, "own", 50, 0, { osc: "/own 2" }),
      cueOf(d, "other", 75, 1),
    ],
  }));
  expect(events(doc).map((event) => event.text)).toEqual(["/type 1", "/own 2"]);
});

test("names in braces are replaced from the cue before it is read", () => {
  const doc = project((d) => ({
    ...d,
    cues: [
      cueOf(d, "a", 50, 0, {
        osc: "/cue/{CueID}/start {PositionSeconds} {PositionHHMMSSFF} {CueLabel} {CueType} {Command} {Note} {Fade} {OutFade}",
        number: "12",
        label: 'Say "hi"',
        command: "go 5",
        note: "n",
        fadeUp: 2.5,
        fadeDown: 1,
      }),
    ],
  }));
  // 50 frames at 25 fps is 2 s into the music; the track's offset is 01:00:00:00.
  expect(events(doc)[0]?.text).toBe(
    '/cue/12/start 2.0 "01:00:02:00" "Say \\"hi\\"" "Lighting" "go 5" "n" 2.5 1.0',
  );
});

test("a fade to the next cue, and no fade, are 0.0", () => {
  const doc = project((d) => ({
    ...d,
    cues: [cueOf(d, "a", 0, 0, { osc: "/f {Fade} {OutFade}", fadeToNext: true })],
  }));
  expect(events(doc)[0]?.text).toBe("/f 0.0 0.0");
});

test("a cue whose message is empty, blank or unreadable sends nothing", () => {
  const doc = project((d) => ({
    ...d,
    cues: [
      cueOf(d, "empty", 10),
      cueOf(d, "blank", 20, 0, { osc: "   " }),
      cueOf(d, "bad", 30, 0, { osc: "/a 1,5" }),
      cueOf(d, "noslash", 40, 0, { osc: "go" }),
      cueOf(d, "gone", 50, 0, { osc: "/a {CueID}x", number: null }),
      cueOf(d, "good", 60, 0, { osc: "/ok" }),
    ],
  }));
  // "gone" reads `/a ""x` once the empty number is put in, which is not a cell.
  expect(events(doc).map((event) => event.text)).toEqual(["/ok"]);
});

test("only the cues of the track are in", () => {
  const doc = project((d) => ({
    ...d,
    cues: [cueOf(d, "a", 10, 0, { osc: "/a" }), cueOf(d, "b", 10, 0, { osc: "/b" }, 1)],
  }));
  expect(events(doc, 0).map((event) => event.text)).toEqual(["/a"]);
  expect(events(doc, 1).map((event) => event.text)).toEqual(["/b"]);
});

test("a cue of a type hidden project wide is not sent, as it is not shown or exported", () => {
  const doc = project((d) => ({
    ...d,
    cueTypeVisibility: "project",
    cueTypes: d.cueTypes.map((type, index) => (index === 1 ? { ...type, hidden: true } : type)),
    cues: [cueOf(d, "a", 10, 0, { osc: "/shown" }), cueOf(d, "b", 20, 1, { osc: "/hidden" })],
  }));
  expect(events(doc).map((event) => event.text)).toEqual(["/shown"]);
});

test("a cue of a type hidden on one track is still sent on another", () => {
  const doc = project((d) => {
    const hidden = d.cueTypes[1]?.id ?? "";
    return {
      ...d,
      tracks: d.tracks.map((track, index) =>
        index === 0 ? { ...track, hiddenCueTypes: [hidden] } : track,
      ),
      cues: [
        cueOf(d, "a", 10, 1, { osc: "/on a" }),
        cueOf(d, "b", 20, 1, { osc: "/on b" }, 1),
        cueOf(d, "c", 30, 0, { osc: "/shown on a" }),
      ],
    };
  });
  expect(events(doc, 0).map((event) => event.text)).toEqual(["/shown on a"]);
  expect(events(doc, 1).map((event) => event.text)).toEqual(["/on b"]);
});

test("a locked type is still sent", () => {
  const doc = project((d) => ({
    ...d,
    cueTypes: d.cueTypes.map((type, index) => (index === 0 ? { ...type, locked: true } : type)),
    cues: [cueOf(d, "a", 10, 0, { osc: "/locked" })],
  }));
  expect(events(doc).map((event) => event.text)).toEqual(["/locked"]);
});

test("the events are in time order, and cues on one frame keep the order of the list", () => {
  const doc = project((d) => ({
    ...d,
    cues: [
      cueOf(d, "late", 90, 0, { osc: "/late" }),
      cueOf(d, "first", 30, 0, { osc: "/first" }),
      cueOf(d, "tie1", 60, 0, { osc: "/tie1" }),
      cueOf(d, "tie2", 60, 1, { osc: "/tie2" }),
      cueOf(d, "tie3", 60, 2, { osc: "/tie3" }),
    ],
  }));
  expect(events(doc).map((event) => event.text)).toEqual([
    "/first",
    "/tie1",
    "/tie2",
    "/tie3",
    "/late",
  ]);
});

test("a destination in square brackets stays in the text for the engine to read", () => {
  const doc = project((d) => ({
    ...d,
    cues: [cueOf(d, "a", 10, 0, { osc: "[QLab main] /cue/{CueID}/start", number: "3" })],
  }));
  expect(events(doc)).toEqual([{ sample: samples(10), dest: 0, text: "[QLab main] /cue/3/start" }]);
});

test("a follower is sent where its frame is", () => {
  const doc = project((d) => ({
    ...d,
    cues: [
      cueOf(d, "a", 25, 0, { osc: "/a" }),
      cueOf(d, "b", 50, 0, { osc: "/b", trigger: { kind: "withPrevious", delaySeconds: 1 } }),
    ],
  }));
  expect(events(doc).map((event) => event.sample)).toEqual([samples(25), samples(50)]);
});

test("a track that is not there has no events", () => {
  const doc = project();
  expect(oscEvents(doc, "nobody", samples)).toEqual([]);
});
