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
