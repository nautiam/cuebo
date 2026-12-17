import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, expect, test } from "vitest";
import { MemoryBackend } from "../backend/memory";
import type { ProjectDocument } from "../backend/port";
import { useDocument } from "../document/store";
import { useTrackMedia } from "../project/mediaCache";
import { boot } from "../services";
import { updateSection } from "../settings/store";
import { sampleProject } from "../test/app";
import { createMockTransport } from "../transport/mock";
import { dropCue } from "./drop";
import { toggleSolo } from "./session";

const transport = createMockTransport(() => 0);
const reach = { transport };

async function open(doc: ProjectDocument) {
  await boot(new MemoryBackend(), "en", transport);
  act(() => {
    useDocument.getState().reset(doc, true);
    useDocument.getState().selectTrack(doc.tracks[0]?.id ?? null);
  });
  const track = doc.tracks[0];
  if (!track) return doc;
  const media = renderHook(() => useTrackMedia(track.id));
  if (track.media.main) await waitFor(() => expect(media.result.current.status).toBe("ready"));
  // 60 s at 48 kHz, as the memory backend makes up for any path.
  transport.load({
    id: track.id,
    sampleRate: 48000,
    frames: track.media.main ? 2880000 : 0,
    preRollSamples: 96000,
    mediaPath: track.media.main?.absolutePath ?? null,
    frameRate: track.frameRate,
    offsetFrames: track.offsetFrames,
    ltcChannels: [],
    mainGainDb: 0,
    aux: [null, null],
  });
  return doc;
}

const cues = () => useDocument.getState().document.cues;
const typeId = (doc: ProjectDocument, index = 0) => doc.cueTypes[index]?.id ?? "";

beforeEach(() => {
  transport.load(null);
});

test("a cue lands on the playhead's frame on the selected track", async () => {
  const doc = await open(sampleProject(["/music/song.wav"]));
  transport.seek(96000);
  const id = dropCue(typeId(doc, 1), reach);
  expect(cues()).toHaveLength(1);
  expect(cues()[0]).toMatchObject({
    id,
    frame: 60,
    typeId: typeId(doc, 1),
    trackId: doc.tracks[0]?.id,
  });
  expect(useDocument.getState().selectedCueIds).toEqual([id]);
});

test("in the pre-roll a cue lands on the first frame", async () => {
  const doc = await open(sampleProject(["/music/song.wav"]));
  transport.seek(-48000);
  expect(transport.getState().positionSamples).toBe(-48000);
  dropCue(typeId(doc), reach);
  expect(cues()[0]?.frame).toBe(0);
});

test("at the end of the music a cue lands on the frame of the last sample", async () => {
  const doc = await open(sampleProject(["/music/song.wav"]));
  transport.seek(2880000);
  dropCue(typeId(doc), reach);
  expect(cues()[0]?.frame).toBe(1799);
});

test("on a track without audio a cue lands on frame 0", async () => {
  const doc = await open(sampleProject([null]));
  dropCue(typeId(doc), reach);
  expect(cues()[0]?.frame).toBe(0);
});

test("the same type on the same frame selects the cue already there", async () => {
  const doc = await open(sampleProject(["/music/song.wav"]));
  transport.seek(48000);
  const first = dropCue(typeId(doc), reach);
  act(() => useDocument.getState().selectCues([]));
  const second = dropCue(typeId(doc), reach);
  expect(second).toBe(first);
  expect(cues()).toHaveLength(1);
  expect(useDocument.getState().selectedCueIds).toEqual([first]);
  dropCue(typeId(doc, 1), reach);
  expect(cues()).toHaveLength(2);
});

test("a new cue takes the default fade from the settings", async () => {
  const doc = await open(sampleProject(["/music/song.wav"]));
  await updateSection("cues", { defaultFadeSeconds: 2 });
  dropCue(typeId(doc), reach);
  expect(cues()[0]).toMatchObject({ fadeUp: 2, fadeDown: null, fadeToNext: false });
});

test("nothing is dropped on a hidden, locked or dimmed type, or without a track", async () => {
  const doc = await open(sampleProject(["/music/song.wav"]));
  const store = useDocument.getState();
  act(() => {
    store.setCueTypeShown(store.selectedTrackId, typeId(doc, 0), false);
    store.setCueTypeLocked(typeId(doc, 1), true);
  });
  toggleSolo(typeId(doc, 3));
  expect(dropCue(typeId(doc, 0), reach)).toBeNull();
  expect(dropCue(typeId(doc, 1), reach)).toBeNull();
  expect(dropCue(typeId(doc, 2), reach)).toBeNull();
  expect(dropCue("no-such-type", reach)).toBeNull();
  expect(cues()).toHaveLength(0);
  expect(dropCue(typeId(doc, 3), reach)).not.toBeNull();

  await open(sampleProject([]));
  expect(dropCue(typeId(doc, 3), reach)).toBeNull();
});
