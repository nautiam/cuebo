import { beforeEach, expect, test } from "vitest";
import { newProject } from "./defaults";
import { useDocument } from "./store";

const input = { mediaPath: null, frameRate: "30", preRollSeconds: 0 } as const;

beforeEach(() => {
  useDocument.getState().reset(newProject(crypto.randomUUID.bind(crypto)), true);
});

test("adding a track selects it and makes the document dirty", () => {
  const { addTrack } = useDocument.getState();
  const id = addTrack(input);
  const state = useDocument.getState();
  expect(state.document.tracks.map((t) => t.id)).toEqual([id]);
  expect(state.selectedTrackId).toBe(id);
  expect(state.dirty).toBe(true);
});

test("undo and redo restore the document and keep the selection valid", () => {
  const store = useDocument.getState();
  const first = store.addTrack(input);
  const second = store.addTrack(input);
  useDocument.getState().undo();
  expect(useDocument.getState().document.tracks.map((t) => t.id)).toEqual([first]);
  expect(useDocument.getState().selectedTrackId).toBe(first);
  useDocument.getState().redo();
  expect(useDocument.getState().document.tracks.map((t) => t.id)).toEqual([first, second]);
  expect(useDocument.getState().canUndo).toBe(true);
  expect(useDocument.getState().canRedo).toBe(false);
});

test("removing the selected track selects its neighbour", () => {
  const store = useDocument.getState();
  const a = store.addTrack(input);
  const b = store.addTrack(input);
  const c = store.addTrack(input);
  useDocument.getState().selectTrack(b);
  useDocument.getState().removeTrack(b);
  expect(useDocument.getState().selectedTrackId).toBe(c);
  useDocument.getState().removeTrack(c);
  expect(useDocument.getState().selectedTrackId).toBe(a);
  useDocument.getState().removeTrack(a);
  expect(useDocument.getState().selectedTrackId).toBeNull();
});

test("markSaved clears dirty until the next change, and undo past the save is dirty again", () => {
  const store = useDocument.getState();
  store.addTrack(input);
  useDocument.getState().markSaved();
  expect(useDocument.getState().dirty).toBe(false);
  useDocument.getState().undo();
  expect(useDocument.getState().dirty).toBe(true);
  useDocument.getState().redo();
  expect(useDocument.getState().dirty).toBe(false);
});

test("reset replaces the document, clears the history and selects the first track", () => {
  const store = useDocument.getState();
  store.addTrack(input);
  const other = newProject(crypto.randomUUID.bind(crypto));
  useDocument.getState().reset(other, false);
  const state = useDocument.getState();
  expect(state.document).toBe(other);
  expect(state.canUndo).toBe(false);
  expect(state.dirty).toBe(true);
  expect(state.selectedTrackId).toBeNull();
});

test("a refused change leaves the document and the history untouched", () => {
  const store = useDocument.getState();
  const id = store.addTrack(input);
  const before = useDocument.getState().document;
  expect(() =>
    useDocument
      .getState()
      .setTrackTiming(id, { frameRate: "30", offsetFrames: -5, preRollSeconds: 0 }),
  ).toThrow(RangeError);
  expect(useDocument.getState().document).toBe(before);
});

function withCues() {
  const store = useDocument.getState();
  const trackId = store.addTrack(input);
  const typeId = store.document.cueTypes[0]?.id ?? "";
  const ids = useDocument.getState().addCues([
    { trackId, typeId, frame: 10 },
    { trackId, typeId, frame: 20 },
  ]);
  return { trackId, typeId, ids };
}

test("a cue edit is one undo step", () => {
  const { ids } = withCues();
  const before = useDocument.getState().history.past.length;
  useDocument.getState().moveCues(ids, 5, null);
  expect(useDocument.getState().history.past.length).toBe(before + 1);
  expect(useDocument.getState().document.cues.map((cue) => cue.frame)).toEqual([15, 25]);
  useDocument.getState().moveCues(ids, 0, null);
  expect(useDocument.getState().history.past.length).toBe(before + 1);
  useDocument.getState().undo();
  expect(useDocument.getState().document.cues.map((cue) => cue.frame)).toEqual([10, 20]);
});

test("undo after a cue edit restores the cue and keeps a valid selection", () => {
  const { ids } = withCues();
  useDocument.getState().selectCues(ids, ids[0]);
  expect(useDocument.getState().selectedCueIds).toEqual(ids);
  useDocument.getState().removeCues([ids[0] ?? ""]);
  expect(useDocument.getState().selectedCueIds).toEqual([ids[1]]);
  expect(useDocument.getState().cueAnchorId).toBeNull();
  useDocument.getState().undo();
  expect(useDocument.getState().document.cues.map((cue) => cue.id)).toEqual(ids);
  expect(useDocument.getState().selectedCueIds).toEqual([ids[1]]);
});

test("changing track clears the cue selection", () => {
  const { ids, trackId } = withCues();
  const other = useDocument.getState().addTrack(input);
  useDocument.getState().selectTrack(trackId);
  useDocument.getState().selectCues(ids);
  useDocument.getState().selectTrack(trackId);
  expect(useDocument.getState().selectedCueIds).toEqual(ids);
  useDocument.getState().selectTrack(other);
  expect(useDocument.getState().selectedCueIds).toEqual([]);
});

test("cues of a hidden type and cues of other tracks cannot be selected", () => {
  const { ids, typeId, trackId } = withCues();
  const other = useDocument.getState().addTrack(input);
  const [elsewhere] = useDocument.getState().addCues([{ trackId: other, typeId, frame: 1 }]);
  useDocument.getState().selectTrack(trackId);
  useDocument.getState().selectCues([...ids, elsewhere ?? "", "nope"]);
  expect(useDocument.getState().selectedCueIds).toEqual(ids);
  useDocument.getState().setCueTypeHidden(typeId, true);
  expect(useDocument.getState().selectedCueIds).toEqual([]);
});

test("pasting and adding types report what they did", () => {
  const { ids, trackId } = withCues();
  const store = useDocument.getState();
  expect(store.addCueType("Lasers")).not.toBeNull();
  expect(useDocument.getState().addCueType("lasers")).toBeNull();
  expect(useDocument.getState().addTemplateTypes([{ name: "Smoke", color: "#112233" }])).toBe(1);
  const clip = useDocument.getState().copyClip(ids);
  const before = useDocument.getState().history.past.length;
  const pasted = useDocument
    .getState()
    .pasteClip(clip as NonNullable<typeof clip>, trackId, 100, 105);
  expect(pasted.ids).toHaveLength(1);
  expect(pasted.skipped).toBe(1);
  expect(useDocument.getState().history.past.length).toBe(before + 1);
});
