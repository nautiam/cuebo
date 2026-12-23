import { act } from "@testing-library/react";
import { beforeEach, expect, test } from "vitest";
import type { ImportMapping, ImportResult } from "../exchange/importMap";
import { setShowMode } from "../show/showMode";
import { newProject } from "./defaults";
import { EDIT_ACTIONS, type EditAction, NOT_EDITS, useDocument } from "./store";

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
  useDocument.getState().setCueTypeShown(trackId, typeId, false);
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

function showProject() {
  const store = useDocument.getState();
  const a = store.addTrack(input);
  const b = store.addTrack({ ...input, mediaPath: "/music/b.wav" });
  // A video for the offset and visibility edits to change.
  useDocument.getState().setVideoSlot(b, "aux1", "/video/b.mp4");
  // A type hidden on b only, for copying b's visibility to a.
  const other = useDocument.getState().document.cueTypes[1]?.id ?? "";
  useDocument.getState().setCueTypeShown(b, other, false);
  const typeId = useDocument.getState().document.cueTypes[0]?.id ?? "";
  const [c1, c2] = useDocument.getState().addCues([
    { trackId: a, typeId, frame: 30 },
    { trackId: a, typeId, frame: 60 },
  ]);
  useDocument.getState().setCueTrigger([c2 ?? ""], "withPrevious");
  useDocument.getState().addCues([{ trackId: a, typeId, frame: 90 }]);
  // Something to undo and something to redo.
  useDocument.getState().undo();
  const clip = useDocument.getState().copyClip([c1 ?? "", c2 ?? ""]);
  if (!clip || !c1 || !c2) throw new Error("no clip");
  return { a, b, c1, c2, typeId, clip };
}

test("refuses every edit while show mode is on", async () => {
  const { a, b, c1, c2, typeId, clip } = showProject();
  const result: ImportResult = {
    cues: [{ trackId: a, frame: 120, typeName: null }],
    newTypes: ["Lasers"],
    skipped: { unreadable: 0, outside: 0, locked: 0, hidden: 0, duplicate: 0 },
  };
  const mapping: ImportMapping = { header: false, columns: {}, timeFormat: "seconds", typeId };
  const calls: Record<EditAction, () => unknown> = {
    undo: () => useDocument.getState().undo(),
    redo: () => useDocument.getState().redo(),
    addTrack: () => useDocument.getState().addTrack(input),
    addTracks: () => useDocument.getState().addTracks([input, input]),
    duplicateTrack: () => useDocument.getState().duplicateTrack(a, "copy"),
    renameTrack: () => useDocument.getState().renameTrack(a, "New name"),
    setTrackColor: () => useDocument.getState().setTrackColor(a, "#123456"),
    setTrackMedia: () => useDocument.getState().setTrackMedia(a, "/music/new.wav"),
    setVideoSlot: () => useDocument.getState().setVideoSlot(a, "aux2", "/video/a.mp4"),
    setVideoOffset: () => useDocument.getState().setVideoOffset(b, "aux1", 3),
    setVideoHidden: () => useDocument.getState().setVideoHidden(b, "aux1", true),
    setSlotGain: () => useDocument.getState().setSlotGain(b, "aux1", -12),
    setSlotMuted: () => useDocument.getState().setSlotMuted(b, "aux1", true),
    moveTrack: () => useDocument.getState().moveTrack(a, 1),
    removeTrack: () => useDocument.getState().removeTrack(b),
    setTrackTiming: () =>
      useDocument
        .getState()
        .setTrackTiming(a, { frameRate: "25", offsetFrames: 0, preRollSeconds: 2 }),
    setTrackEndOfTrack: () => useDocument.getState().setTrackEndOfTrack(a, "playNext"),
    setTrackLtcChannels: () => useDocument.getState().setTrackLtcChannels(a, [1]),
    applyLtcFromFiles: () =>
      useDocument.getState().applyLtcFromFiles([{ trackId: a, rate: "25", ltcChannels: [1] }]),
    change: () => useDocument.getState().change((doc) => ({ ...doc, cues: [] })),
    addCueType: () => useDocument.getState().addCueType("Lasers"),
    renameCueType: () => useDocument.getState().renameCueType(typeId, "Light"),
    setCueTypeColor: () => useDocument.getState().setCueTypeColor(typeId, "#654321"),
    moveCueType: () => useDocument.getState().moveCueType(typeId, 3),
    setCueTypeShown: () => useDocument.getState().setCueTypeShown(a, typeId, false),
    setCueTypeVisibility: () => useDocument.getState().setCueTypeVisibility("project"),
    resetToUsedTypes: () => useDocument.getState().resetToUsedTypes(),
    copyTypeVisibilityToAllTracks: () => useDocument.getState().copyTypeVisibilityToAllTracks(b),
    setCueTypeLocked: () => useDocument.getState().setCueTypeLocked(typeId, true),
    removeCueType: () => useDocument.getState().removeCueType(typeId),
    addTemplateTypes: () =>
      useDocument.getState().addTemplateTypes([{ name: "Haze", color: "#777777" }]),
    addCues: () => useDocument.getState().addCues([{ trackId: a, typeId, frame: 300 }]),
    moveCues: () => useDocument.getState().moveCues([c1], 10, null),
    copyCues: () => useDocument.getState().copyCues([c1], 10, null),
    removeCues: () => useDocument.getState().removeCues([c1, c2]),
    updateCue: () => useDocument.getState().updateCue(c1, { label: "changed" }),
    renumberCues: () => useDocument.getState().renumberCues([c1, c2], "1", "1"),
    setCueTrigger: () => useDocument.getState().setCueTrigger([c2], "afterPrevious"),
    setCueType: () =>
      useDocument
        .getState()
        .setCueType([c1], useDocument.getState().document.cueTypes[1]?.id ?? ""),
    setCueTriggerDelay: () => useDocument.getState().setCueTriggerDelay([c2], 2),
    setCueOsc: () => useDocument.getState().setCueOsc(c1, "/go 1"),
    setCueCommand: () => useDocument.getState().setCueCommand(c1, "go 5"),
    setCueTypeOsc: () => useDocument.getState().setCueTypeOsc(typeId, "/type 1"),
    importCues: () => useDocument.getState().importCues(result, mapping),
    pasteClip: () => useDocument.getState().pasteClip(clip, b, 500, null),
  };
  // Every edit the store lists is tried here, so a new one cannot slip past unnoticed.
  expect(Object.keys(calls).sort()).toEqual([...EDIT_ACTIONS].sort());

  // Each call changes the document when show mode is off, so the test can tell.
  const before = useDocument.getState();
  for (const name of EDIT_ACTIONS) {
    act(() => useDocument.setState(before));
    calls[name]();
    expect(useDocument.getState().history, `${name} edits when show mode is off`).not.toBe(
      before.history,
    );
  }

  act(() => useDocument.setState(before));
  await setShowMode(true);
  const refused: Partial<Record<EditAction, unknown>> = {};
  for (const name of EDIT_ACTIONS) {
    refused[name] = calls[name]();
    const now = useDocument.getState();
    expect(now.history, name).toBe(before.history);
    expect(now.document, name).toEqual(before.document);
  }
  expect(refused).toMatchObject({
    addTrack: "",
    addTracks: [],
    duplicateTrack: "",
    addCueType: null,
    addTemplateTypes: 0,
    addCues: [],
    copyCues: { ids: [], skipped: 0 },
    renumberCues: true,
    importCues: [],
    pasteClip: { ids: [], skipped: 0 },
  });
  await setShowMode(false);
});

test("every store action is either an edit or one show mode leaves alone", () => {
  const actions = Object.entries(useDocument.getState())
    .filter(([, value]) => typeof value === "function")
    .map(([name]) => name)
    .sort();
  expect(actions).toEqual([...EDIT_ACTIONS, ...NOT_EDITS].sort());
});

test("still selects tracks and cues while show mode is on", async () => {
  const { a, b, c1, c2 } = showProject();
  await setShowMode(true);
  const history = useDocument.getState().history;
  useDocument.getState().selectTrack(b);
  expect(useDocument.getState().selectedTrackId).toBe(b);
  useDocument.getState().selectTrack(a);
  useDocument.getState().selectCues([c1, c2], c1);
  expect(useDocument.getState().selectedCueIds).toEqual([c1, c2]);
  expect(useDocument.getState().copyClip([c1])?.cues).toHaveLength(1);
  useDocument.getState().markSaved();
  expect(useDocument.getState().dirty).toBe(false);
  expect(useDocument.getState().history.present).toBe(history.present);
  // Opening or closing a project still replaces the document.
  const other = newProject(() => crypto.randomUUID());
  useDocument.getState().reset(other, true);
  expect(useDocument.getState().document).toBe(other);
  await setShowMode(false);
});

function followerProject() {
  const store = useDocument.getState();
  const trackId = store.addTrack(input);
  const typeId = useDocument.getState().document.cueTypes[0]?.id ?? "";
  const [a, b] = useDocument.getState().addCues([
    { trackId, typeId, frame: 30 },
    { trackId, typeId, frame: 45 },
  ]);
  if (!a || !b) throw new Error("no cues");
  return { trackId, typeId, a, b };
}

const cueAt = (id: string) => useDocument.getState().document.cues.find((cue) => cue.id === id);

test("trigger_edits_are_one_undo_step", () => {
  const { a, b } = followerProject();
  useDocument.getState().setCueTrigger([b], "withPrevious");
  expect(cueAt(b)?.trigger).toEqual({ kind: "withPrevious", delaySeconds: 0.5 });
  useDocument.getState().moveCues([a], 30, null);
  expect([cueAt(a)?.frame, cueAt(b)?.frame]).toEqual([60, 75]);
  useDocument.getState().undo();
  expect([cueAt(a)?.frame, cueAt(b)?.frame]).toEqual([30, 45]);
  useDocument.getState().setCueTriggerDelay([b], 2);
  expect(cueAt(b)?.frame).toBe(90);
  useDocument.getState().undo();
  expect(cueAt(b)).toMatchObject({ frame: 45, trigger: { delaySeconds: 0.5 } });
  useDocument.getState().undo();
  expect(cueAt(b)?.trigger).toBeNull();
});

test("show_mode_refuses_trigger_edits", async () => {
  const { b } = followerProject();
  const history = useDocument.getState().history;
  await setShowMode(true);
  expect(useDocument.getState().setCueTrigger([b], "withPrevious")).toBeUndefined();
  expect(useDocument.getState().setCueTriggerDelay([b], 2)).toBeUndefined();
  expect(useDocument.getState().history).toBe(history);
  await setShowMode(false);
});

test("opening_a_file_does_not_mark_it_dirty", () => {
  const { a, b } = followerProject();
  const opened = useDocument.getState().document;
  // As a file might hold it: the follower's frame does not match its delay.
  const file = {
    ...opened,
    cues: opened.cues.map((cue) =>
      cue.id === b ? { ...cue, trigger: { kind: "withPrevious" as const, delaySeconds: 1 } } : cue,
    ),
  };
  useDocument.getState().reset(file, true);
  expect(cueAt(b)?.frame).toBe(60);
  expect(cueAt(a)?.frame).toBe(30);
  expect(useDocument.getState().dirty).toBe(false);
  expect(useDocument.getState().canUndo).toBe(false);
});

test("pasted_follower_with_no_cue_before_is_tc", () => {
  const { a, b } = followerProject();
  useDocument.getState().setCueTrigger([b], "withPrevious");
  const clip = useDocument.getState().copyClip([a, b]);
  if (!clip) throw new Error("no clip");
  expect(clip.cues[1]?.trigger).toEqual({ kind: "withPrevious", delaySeconds: 0.5 });
  const other = useDocument.getState().addTrack(input);
  // Only the follower: with nothing before it on the new track it becomes a TC cue.
  const lone = { ...clip, cues: clip.cues.slice(1).map((cue) => ({ ...cue, offsetFrames: 0 })) };
  const { ids } = useDocument.getState().pasteClip(lone, other, 300, null);
  expect(cueAt(ids[0] ?? "")).toMatchObject({ frame: 300, trigger: null });
  // With its anchor it follows the pasted anchor.
  const both = useDocument.getState().pasteClip(clip, other, 600, null).ids;
  expect(cueAt(both[1] ?? "")).toMatchObject({ frame: 615, trigger: { delaySeconds: 0.5 } });
});

test("one_undo_after_a_frame_rate_change_restores_a_packed_chain", () => {
  const store = useDocument.getState();
  const trackId = store.addTrack(input);
  const typeId = useDocument.getState().document.cueTypes[0]?.id ?? "";
  const [p, q, ...followers] = useDocument
    .getState()
    .addCues([100, 103, 101, 102, 103, 104, 105].map((frame) => ({ trackId, typeId, frame })));
  useDocument.getState().setCueTrigger(followers, "withPrevious");
  useDocument.getState().setCueTriggerDelay(followers, 0);
  // Five followers of P packed one frame apart, past the TC cue Q three frames after P.
  expect([p, q, ...followers].map((id) => cueAt(id ?? "")?.frame)).toEqual([
    100, 103, 101, 102, 103, 104, 105,
  ]);
  const before = useDocument.getState().document;

  useDocument
    .getState()
    .setTrackTiming(trackId, { frameRate: "24", offsetFrames: 0, preRollSeconds: 0 });
  expect(useDocument.getState().document).not.toEqual(before);
  useDocument.getState().undo();
  expect(useDocument.getState().document).toEqual(before);
  expect(useDocument.getState().canUndo).toBe(true);
});

const hiddenOn = (trackId: string) =>
  useDocument.getState().document.tracks.find((track) => track.id === trackId)?.hiddenCueTypes;

test("a new project shows cue types per track", () => {
  expect(useDocument.getState().document.cueTypeVisibility).toBe("perTrack");
});

test("showing or hiding a type on a track is one undo step and leaves other tracks alone", () => {
  const store = useDocument.getState();
  const a = store.addTrack(input);
  const b = store.addTrack(input);
  const typeId = store.document.cueTypes[1]?.id ?? "";
  useDocument.getState().setCueTypeShown(a, typeId, false);
  expect(hiddenOn(a)).toEqual([typeId]);
  expect(hiddenOn(b)).toEqual([]);
  useDocument.getState().undo();
  expect(hiddenOn(a)).toEqual([]);
});

test("a new track hides what the selected track hides; with none selected it shows every type", () => {
  const store = useDocument.getState();
  const a = store.addTrack(input);
  const [first, second] = store.document.cueTypes.map((type) => type.id);
  useDocument.getState().setCueTypeShown(a, first ?? "", false);
  useDocument.getState().setCueTypeShown(a, second ?? "", false);
  const b = useDocument.getState().addTrack(input);
  expect(hiddenOn(b)).toEqual([first, second]);
  useDocument.getState().selectTrack(null);
  const [c] = useDocument.getState().addTracks([input]);
  expect(hiddenOn(c ?? "")).toEqual([]);
});

test("reset to used types and the change of mode are one undo step each", () => {
  const store = useDocument.getState();
  const a = store.addTrack(input);
  const types = store.document.cueTypes.map((type) => type.id);
  useDocument.getState().addCues([{ trackId: a, typeId: types[2] ?? "", frame: 10 }]);
  const steps = useDocument.getState().history.past.length;
  useDocument.getState().resetToUsedTypes();
  expect(hiddenOn(a)).toEqual(types.filter((_, index) => index !== 2));
  expect(useDocument.getState().history.past.length).toBe(steps + 1);
  useDocument.getState().setCueTypeVisibility("project");
  expect(useDocument.getState().document.cueTypeVisibility).toBe("project");
  expect(useDocument.getState().history.past.length).toBe(steps + 2);
  useDocument.getState().undo();
  expect(useDocument.getState().document.cueTypeVisibility).toBe("perTrack");
});

test("copying a track's visibility to every track is one undo step", () => {
  const store = useDocument.getState();
  const a = store.addTrack(input);
  useDocument.getState().selectTrack(null);
  const b = useDocument.getState().addTrack(input);
  const typeId = store.document.cueTypes[1]?.id ?? "";
  useDocument.getState().setCueTypeShown(a, typeId, false);
  const steps = useDocument.getState().history.past.length;
  useDocument.getState().copyTypeVisibilityToAllTracks(a);
  expect(hiddenOn(b)).toEqual([typeId]);
  expect(useDocument.getState().history.past.length).toBe(steps + 1);
  // Nothing left to copy: no step.
  useDocument.getState().copyTypeVisibilityToAllTracks(a);
  expect(useDocument.getState().history.past.length).toBe(steps + 1);
  useDocument.getState().undo();
  expect(hiddenOn(b)).toEqual([]);
});
