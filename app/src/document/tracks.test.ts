import { act } from "@testing-library/react";
import { expect, test } from "vitest";
import type { Cue, MediaSlot, ProjectDocument } from "../backend/port";
import { readFixture } from "../test/fixtures";
import {
  formatTimecode,
  frameNumberFromTimecode,
  parseTimecode,
  timecodeFromFrameNumber,
} from "../timecode/timecode";
import { newProject, TRACK_COLORS } from "./defaults";
import { useDocument } from "./store";
import {
  addTrack,
  applyLtcFromFiles,
  duplicateTrack,
  moveTrack,
  offsetAtRate,
  removeTrack,
  renameTrack,
  setSlotGain,
  setSlotMuted,
  setTrackColor,
  setTrackEndOfTrack,
  setTrackLtcChannels,
  setTrackMedia,
  setTrackTiming,
  setVideoHidden,
  setVideoOffset,
  setVideoSlot,
  trackNameFromPath,
} from "./tracks";

function ids(): () => string {
  let n = 0;
  return () => `id-${++n}`;
}

function cue(id: string, trackId: string, frame: number, typeId: string): Cue {
  return {
    id,
    trackId,
    frame,
    typeId,
    label: "",
    number: null,
    fadeUp: null,
    fadeDown: null,
    fadeToNext: false,
    note: "",
    trigger: null,
    osc: "",
    command: "",
  };
}

function projectWithTracks(count: number): { doc: ProjectDocument; newId: () => string } {
  const newId = ids();
  let doc = newProject(newId);
  for (let i = 0; i < count; i++) {
    doc = addTrack(doc, { mediaPath: null, frameRate: "30", preRollSeconds: 0 }, newId);
  }
  return { doc, newId };
}

function offsetOf(text: string, rate: "24" | "25" | "29.97" | "30"): number {
  const tc = parseTimecode(text, rate);
  if (!tc.ok) throw new Error(text);
  const n = frameNumberFromTimecode(tc.value, rate);
  if (!n.ok) throw new Error(text);
  return n.value;
}

test("a new track takes the next colour, offset 0 and the given defaults", () => {
  const { doc } = projectWithTracks(9);
  expect(doc.tracks.map((t) => t.color)).toEqual([...TRACK_COLORS, TRACK_COLORS[0]]);
  const newId = ids();
  const one = addTrack(
    newProject(newId),
    { mediaPath: null, frameRate: "25", preRollSeconds: 5 },
    newId,
  );
  expect(one.tracks[0]).toMatchObject({ frameRate: "25", preRollSeconds: 5, offsetFrames: 0 });
  expect(one.tracks[0]?.media).toEqual({ main: null, aux1: null, aux2: null });
});

test("a track made from a file is named after it", () => {
  expect(trackNameFromPath("Mở màn.final.wav")).toBe("Mở màn.final");
  expect(trackNameFromPath("noext")).toBe("noext");
  expect(trackNameFromPath(".hidden")).toBe(".hidden");
  const newId = ids();
  const doc = addTrack(
    newProject(newId),
    { mediaPath: "C:\\Shows\\Mở màn.wav", frameRate: "30", preRollSeconds: 0 },
    newId,
  );
  expect(doc.tracks[0]?.name).toBe("Mở màn");
  expect(doc.tracks[0]?.media.main).toEqual({
    relativePath: null,
    absolutePath: "C:\\Shows\\Mở màn.wav",
    offsetSeconds: 0,
    hidden: false,
    gainDb: 0,
    muted: false,
  });
});

test("a track without a file is named Track N", () => {
  const { doc } = projectWithTracks(2);
  expect(doc.tracks.map((t) => t.name)).toEqual(["Track 1", "Track 2"]);
});

test("a given name wins over the file name", () => {
  const newId = ids();
  const doc = addTrack(
    newProject(newId),
    { name: "Opening", mediaPath: "/a/b.wav", frameRate: "30", preRollSeconds: 0 },
    newId,
  );
  expect(doc.tracks[0]?.name).toBe("Opening");
});

test("rename, colour and media change only their field", () => {
  const { doc } = projectWithTracks(2);
  const id = doc.tracks[1]?.id ?? "";
  const renamed = renameTrack(doc, id, "Finale");
  const coloured = setTrackColor(renamed, id, "#FFFFFF");
  const linked = setTrackMedia(coloured, id, "/music/finale.flac");
  expect(linked.tracks[1]).toEqual({
    ...doc.tracks[1],
    name: "Finale",
    color: "#FFFFFF",
    media: {
      main: {
        relativePath: null,
        absolutePath: "/music/finale.flac",
        offsetSeconds: 0,
        hidden: false,
        gainDb: 0,
        muted: false,
      },
      aux1: null,
      aux2: null,
    },
  });
  expect(linked.tracks[0]).toBe(doc.tracks[0]);
  expect(setTrackMedia(linked, id, null).tracks[1]?.media.main).toBeNull();
  expect(renameTrack(doc, "missing", "x")).toBe(doc);
});

test("moving a track changes only the order", () => {
  const { doc } = projectWithTracks(3);
  const [a, b, c] = doc.tracks;
  const moved = moveTrack(doc, a?.id ?? "", 2);
  expect(moved.tracks).toEqual([b, c, a]);
  expect(moveTrack(doc, c?.id ?? "", 0).tracks).toEqual([c, a, b]);
  expect(moveTrack(doc, a?.id ?? "", 99).tracks).toEqual([b, c, a]);
  expect(moveTrack(doc, a?.id ?? "", 0)).toBe(doc);
});

test("removing a track removes its cues and leaves the others", () => {
  const { doc } = projectWithTracks(2);
  const [a, b] = doc.tracks;
  const type = doc.cueTypes[0]?.id ?? "";
  const withCues = {
    ...doc,
    cues: [cue("c1", a?.id ?? "", 10, type), cue("c2", b?.id ?? "", 20, type)],
  };
  const removed = removeTrack(withCues, a?.id ?? "");
  expect(removed.tracks).toEqual([b]);
  expect(removed.cues.map((c) => c.id)).toEqual(["c2"]);
});

test("changing the frame rate keeps every cue at the same real time", () => {
  const { doc } = projectWithTracks(2);
  const [a, b] = doc.tracks;
  const type = doc.cueTypes[0]?.id ?? "";
  const withCues = {
    ...doc,
    cues: [
      cue("c1", a?.id ?? "", 300, type),
      cue("c2", a?.id ?? "", 1800, type),
      cue("other", b?.id ?? "", 300, type),
    ],
  };
  const retime = (frameRate: "24" | "25" | "29.97" | "30", from = withCues) =>
    setTrackTiming(from, a?.id ?? "", { frameRate, offsetFrames: 0, preRollSeconds: 0 });

  const at25 = retime("25");
  expect(at25.cues.map((c) => c.frame)).toEqual([250, 1500, 300]);
  expect(retime("29.97").cues.map((c) => c.frame)).toEqual([299, 1798, 300]);

  const from25 = { ...at25, cues: [cue("c1", a?.id ?? "", 251, type)] };
  expect(retime("24", from25).cues[0]?.frame).toBe(240);
});

test("changing the frame rate keeps the offset's displayed timecode", () => {
  const { doc } = projectWithTracks(1);
  const id = doc.tracks[0]?.id ?? "";
  const withOffset = (text: string) =>
    setTrackTiming(doc, id, {
      frameRate: "30",
      offsetFrames: offsetOf(text, "30"),
      preRollSeconds: 0,
    });
  const shown = (d: ProjectDocument) => {
    const track = d.tracks[0];
    if (!track) throw new Error("no track");
    return formatTimecode(timecodeFromFrameNumber(track.offsetFrames, track.frameRate));
  };
  const change = (d: ProjectDocument, frameRate: "24" | "25" | "29.97" | "30") => {
    const track = d.tracks[0];
    if (!track) throw new Error("no track");
    return setTrackTiming(d, id, {
      frameRate,
      offsetFrames: offsetAtRate(track.offsetFrames, track.frameRate, frameRate),
      preRollSeconds: track.preRollSeconds,
    });
  };

  const hour = change(withOffset("01:00:00:00"), "25");
  expect(hour.tracks[0]?.offsetFrames).toBe(90000);
  expect(shown(hour)).toBe("01:00:00:00");
  expect(shown(change(withOffset("00:00:00:29"), "25"))).toBe("00:00:00:24");
  expect(shown(change(withOffset("00:01:00:00"), "29.97"))).toBe("00:01:00:02");
  expect(shown(change(withOffset("00:10:00:00"), "29.97"))).toBe("00:10:00:00");
});

test("setting an offset and pre-roll without changing the rate leaves cues alone", () => {
  const { doc } = projectWithTracks(1);
  const id = doc.tracks[0]?.id ?? "";
  const type = doc.cueTypes[0]?.id ?? "";
  const withCue = { ...doc, cues: [cue("c1", id, 123, type)] };
  const next = setTrackTiming(withCue, id, {
    frameRate: "30",
    offsetFrames: 108000,
    preRollSeconds: 5,
  });
  expect(next.tracks[0]).toMatchObject({ offsetFrames: 108000, preRollSeconds: 5 });
  expect(next.cues).toBe(withCue.cues);
});

test("timing outside the valid range is refused", () => {
  const { doc } = projectWithTracks(1);
  const id = doc.tracks[0]?.id ?? "";
  const bad = [
    { frameRate: "30", offsetFrames: -1, preRollSeconds: 0 },
    { frameRate: "30", offsetFrames: 2592000, preRollSeconds: 0 },
    { frameRate: "30", offsetFrames: 1.5, preRollSeconds: 0 },
    { frameRate: "30", offsetFrames: 0, preRollSeconds: -1 },
    { frameRate: "30", offsetFrames: 0, preRollSeconds: 3601 },
    { frameRate: "30", offsetFrames: 0, preRollSeconds: Number.NaN },
  ] as const;
  for (const timing of bad) {
    expect(() => setTrackTiming(doc, id, timing), JSON.stringify(timing)).toThrow(RangeError);
  }
});

test("the TypeScript model has the same keys as the Rust fixture", () => {
  const fixture = JSON.parse(readFixture("project-v8.cuebo"));
  const newId = ids();
  const doc = addTrack(
    newProject(newId),
    { mediaPath: "/a/b.wav", frameRate: "30", preRollSeconds: 0 },
    newId,
  );
  const keys = (value: object) => Object.keys(value).sort();
  const track = doc.tracks[0];
  if (!track?.media.main) throw new Error("no track");

  expect(keys(doc)).toEqual(keys(fixture).filter((k) => k !== "format" && k !== "schemaVersion"));
  expect(keys(track)).toEqual(keys(fixture.tracks[0]));
  expect(keys(track.media)).toEqual(keys(fixture.tracks[0].media));
  expect(keys(track.media.main)).toEqual(keys(fixture.tracks[0].media.main));
  expect(keys(track.media.main)).toEqual(keys(fixture.tracks[0].media.aux1));
  expect(keys(doc.cueTypes[0] ?? {})).toEqual(keys(fixture.cueTypes[0]));
  expect(keys(cue("c", "t", 0, "y"))).toEqual(keys(fixture.cues[0]));

  expect(doc.cueTypes.map((t) => [t.name, t.color])).toEqual(
    fixture.cueTypes.map((t: { name: string; color: string }) => [t.name, t.color]),
  );
});

test("sets and undoes the end of track choice", () => {
  const { doc } = projectWithTracks(2);
  const [first, second] = doc.tracks.map((track) => track.id);
  const changed = setTrackEndOfTrack(doc, first ?? "", "playNext");
  expect(changed.tracks.map((track) => track.endOfTrack)).toEqual(["playNext", null]);
  expect(setTrackEndOfTrack(changed, first ?? "", null).tracks[0]?.endOfTrack).toBeNull();
  expect(setTrackEndOfTrack(doc, "nope", "advance")).toBe(doc);

  act(() => useDocument.getState().reset(doc, true));
  act(() => useDocument.getState().setTrackEndOfTrack(second ?? "", "advance"));
  expect(useDocument.getState().document.tracks[1]?.endOfTrack).toBe("advance");
  expect(useDocument.getState().dirty).toBe(true);
  act(() => useDocument.getState().undo());
  expect(useDocument.getState().document.tracks[1]?.endOfTrack).toBeNull();
  act(() => useDocument.getState().redo());
  expect(useDocument.getState().document.tracks[1]?.endOfTrack).toBe("advance");
});

test("a duplicated track keeps its end of track choice", () => {
  const { doc: base, newId } = projectWithTracks(2);
  const first = base.tracks[0]?.id ?? "";
  const doc = setTrackEndOfTrack(base, first, "advance");
  const result = duplicateTrack(doc, first, "Track 1 copy", newId);
  expect(result.doc.tracks.find((track) => track.id === result.id)?.endOfTrack).toBe("advance");
});

test("new tracks follow the settings", () => {
  const { doc } = projectWithTracks(2);
  expect(doc.tracks.map((track) => track.endOfTrack)).toEqual([null, null]);
});

test("a duplicate sits after the original with its cues under new ids", () => {
  const { doc: base, newId } = projectWithTracks(3);
  const [first, second] = base.tracks.map((track) => track.id);
  const typeId = base.cueTypes[0]?.id ?? "";
  const doc = {
    ...base,
    cues: [
      cue("a", first ?? "", 30, typeId),
      cue("b", first ?? "", 60, typeId),
      cue("c", second ?? "", 90, typeId),
    ],
  };
  const result = duplicateTrack(doc, first ?? "", "Track 1 copy", newId);
  expect(result.doc.tracks.map((track) => track.name)).toEqual([
    "Track 1",
    "Track 1 copy",
    "Track 2",
    "Track 3",
  ]);
  const copy = result.doc.tracks[1];
  expect(copy).toMatchObject({ ...doc.tracks[0], id: result.id, name: "Track 1 copy" });
  const copied = result.doc.cues.filter((c) => c.trackId === result.id);
  expect(copied.map((c) => c.frame)).toEqual([30, 60]);
  expect(copied.some((c) => ["a", "b", "c"].includes(c.id))).toBe(false);
  expect(result.doc.cues.filter((c) => c.trackId !== result.id)).toEqual(doc.cues);
  expect(duplicateTrack(doc, "nope", "x", newId).doc).toBe(doc);
});

test("the channels set aside are sorted, without repeats, and a same set is no change", () => {
  const newId = ids();
  const doc = addTrack(
    newProject(newId),
    { mediaPath: "/a/b.wav", frameRate: "30", preRollSeconds: 0 },
    newId,
  );
  const id = doc.tracks[0]?.id ?? "";
  expect(doc.tracks[0]?.ltcChannels).toEqual([]);
  const set = setTrackLtcChannels(doc, id, [2, 0, 2]);
  expect(set.tracks[0]?.ltcChannels).toEqual([0, 2]);
  expect(setTrackLtcChannels(set, id, [2, 0])).toBe(set);
  expect(setTrackLtcChannels(set, "nope", [1])).toBe(set);
});

test("applying LTC from files sets rate, offset and channels, and keeps the cues in the music", () => {
  const newId = ids();
  let doc = addTrack(
    newProject(newId),
    { mediaPath: "/a/b.wav", frameRate: "30", preRollSeconds: 3 },
    newId,
  );
  const id = doc.tracks[0]?.id ?? "";
  doc = { ...doc, cues: [cue("c1", id, 30, doc.cueTypes[0]?.id ?? "")] };
  const applied = applyLtcFromFiles(doc, [
    { trackId: id, rate: "25", offsetFrames: 90_000, ltcChannels: [1] },
    { trackId: "gone", rate: "24", ltcChannels: [0] },
  ]);
  expect(applied.tracks[0]).toMatchObject({
    frameRate: "25",
    offsetFrames: 90_000,
    preRollSeconds: 3,
    ltcChannels: [1],
  });
  expect(applied.cues[0]?.frame).toBe(25);
  // With no rate or offset only the channels change.
  const only = applyLtcFromFiles(applied, [{ trackId: id, ltcChannels: [] }]);
  expect(only.tracks[0]).toMatchObject({ frameRate: "25", offsetFrames: 90_000, ltcChannels: [] });
});

test("a video slot takes a file and keeps its offset, visibility and mix when the file changes", () => {
  const { doc } = projectWithTracks(2);
  const id = doc.tracks[1]?.id ?? "";
  const set = setVideoSlot(doc, id, "aux1", "/video/intro.mp4");
  expect(set.tracks[1]?.media).toEqual({
    main: null,
    aux1: {
      relativePath: null,
      absolutePath: "/video/intro.mp4",
      offsetSeconds: 0,
      hidden: false,
      gainDb: 0,
      muted: false,
    },
    aux2: null,
  });
  expect(set.tracks[0]).toBe(doc.tracks[0]);
  const moved = withMix(
    setVideoHidden(setVideoOffset(set, id, "aux1", -2.5), id, "aux1", true),
    "aux1",
    -12.5,
    true,
  );
  const relinked = setVideoSlot(moved, id, "aux1", "/elsewhere/intro.mp4");
  expect(relinked.tracks[1]?.media.aux1).toEqual({
    relativePath: null,
    absolutePath: "/elsewhere/intro.mp4",
    offsetSeconds: -2.5,
    hidden: true,
    gainDb: -12.5,
    muted: true,
  });
  expect(setVideoSlot(relinked, id, "aux1", null).tracks[1]?.media.aux1).toBeNull();
  expect(setVideoSlot(set, id, "aux1", "/video/intro.mp4")).toBe(set);
  expect(setVideoSlot(doc, "nope", "aux2", "/v.mp4")).toBe(doc);
});

/** The second track with `slot` at this volume and mute, as the track dialog will set them. */
function withMix(
  doc: ProjectDocument,
  slot: MediaSlot,
  gainDb: number,
  muted: boolean,
): ProjectDocument {
  return {
    ...doc,
    tracks: doc.tracks.map((track, index) => {
      const media = track.media[slot];
      if (index !== 1 || !media) return track;
      return { ...track, media: { ...track.media, [slot]: { ...media, gainDb, muted } } };
    }),
  };
}

test("a new file in any slot plays at full volume, not muted", () => {
  const newId = ids();
  const added = addTrack(
    newProject(newId),
    { mediaPath: "/a/b.wav", frameRate: "30", preRollSeconds: 0 },
    newId,
  );
  const id = added.tracks[0]?.id ?? "";
  const full = setVideoSlot(setVideoSlot(added, id, "aux1", "/v/1.mp4"), id, "aux2", "/a/2.wav");
  const media = full.tracks[0]?.media;
  for (const slot of ["main", "aux1", "aux2"] as const) {
    expect(media?.[slot], slot).toMatchObject({ gainDb: 0, muted: false });
  }
});

test("a new main file keeps the main volume", () => {
  const { doc } = projectWithTracks(2);
  const id = doc.tracks[1]?.id ?? "";
  const quiet = withMix(setTrackMedia(doc, id, "/music/a.wav"), "main", -6, false);
  expect(setTrackMedia(quiet, id, "/music/b.wav").tracks[1]?.media.main).toMatchObject({
    absolutePath: "/music/b.wav",
    gainDb: -6,
    muted: false,
  });
});

test("a video offset is kept within an hour either way", () => {
  const { doc } = projectWithTracks(1);
  const id = doc.tracks[0]?.id ?? "";
  const set = setVideoSlot(doc, id, "aux2", "/v.webm");
  const offset = (seconds: number) =>
    setVideoOffset(set, id, "aux2", seconds).tracks[0]?.media.aux2?.offsetSeconds;
  expect(offset(12.5)).toBe(12.5);
  expect(offset(-3600)).toBe(-3600);
  expect(offset(3600.001)).toBe(3600);
  expect(offset(-99999)).toBe(-3600);
  expect(setVideoOffset(set, id, "aux2", Number.NaN)).toBe(set);
  expect(setVideoOffset(set, id, "aux2", 0)).toBe(set);
  // An empty slot has nothing to move or hide.
  expect(setVideoOffset(set, id, "aux1", 5)).toBe(set);
  expect(setVideoHidden(set, id, "aux1", true)).toBe(set);
  expect(setVideoHidden(set, id, "aux2", false)).toBe(set);
});

test("each video slot change is one undo step", () => {
  const { doc } = projectWithTracks(1);
  const id = doc.tracks[0]?.id ?? "";
  const aux1 = () => useDocument.getState().document.tracks[0]?.media.aux1;
  act(() => useDocument.getState().reset(doc, true));
  act(() => useDocument.getState().setVideoSlot(id, "aux1", "/v.mp4"));
  act(() => useDocument.getState().setVideoOffset(id, "aux1", 4));
  act(() => useDocument.getState().setVideoHidden(id, "aux1", true));
  expect(aux1()).toMatchObject({ offsetSeconds: 4, hidden: true });
  expect(useDocument.getState().dirty).toBe(true);
  act(() => useDocument.getState().undo());
  expect(aux1()).toMatchObject({ offsetSeconds: 4, hidden: false });
  act(() => useDocument.getState().undo());
  expect(aux1()).toMatchObject({ offsetSeconds: 0, hidden: false });
  act(() => useDocument.getState().undo());
  expect(aux1()).toBeNull();
  expect(useDocument.getState().dirty).toBe(false);
  act(() => useDocument.getState().redo());
  expect(aux1()?.absolutePath).toBe("/v.mp4");
});

test("a slot's volume sits on half decibels from −60 to 0, and an unchanged mix is no edit", () => {
  const { doc } = projectWithTracks(2);
  const id = doc.tracks[1]?.id ?? "";
  const set = setVideoSlot(doc, id, "aux1", "/media/click.wav");
  const gainOf = (next: ProjectDocument) => next.tracks[1]?.media.aux1?.gainDb;
  expect(gainOf(setSlotGain(set, id, "aux1", -12.3))).toBe(-12.5);
  expect(gainOf(setSlotGain(set, id, "aux1", -90))).toBe(-60);
  expect(gainOf(setSlotGain(set, id, "aux1", 6))).toBe(0);
  expect(setSlotGain(set, id, "aux1", Number.NaN)).toBe(set);
  expect(setSlotGain(set, id, "aux1", 0)).toBe(set);
  expect(setSlotGain(set, id, "aux2", -6)).toBe(set);
  const muted = setSlotMuted(set, id, "aux1", true);
  expect(muted.tracks[1]?.media.aux1?.muted).toBe(true);
  expect(setSlotMuted(muted, id, "aux1", true)).toBe(muted);
});
