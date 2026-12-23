import { create, type StoreApi } from "zustand";
import type { CueTypeVisibility, EndOfTrack, MediaSlot, VideoSlot } from "../backend/port";
import { applyImport, type ImportMapping, type ImportResult } from "../exchange/importMap";
import { editsLocked } from "../show/showMode";
import { hiddenTypeIds } from "./cueQueries";
import * as cues from "./cues";
import * as cueTypes from "./cueTypes";
import { newProject, withOscFields } from "./defaults";
import { resolveFollowers } from "./followers";
import { apply, createHistory, type History, isDirty, markSaved, redo, undo } from "./history";
import type { ProjectDocument, TriggerKind } from "./model";
import * as tracks from "./tracks";
import * as visibility from "./visibility";

const newId = () => crypto.randomUUID();

interface DocumentState {
  history: History<ProjectDocument>;
  document: ProjectDocument;
  dirty: boolean;
  canUndo: boolean;
  canRedo: boolean;
  selectedTrackId: string | null;
  /** Outside the undo history. Only cues a person can see on the selected track. */
  selectedCueIds: string[];
  /** Where a Shift-click range starts. */
  cueAnchorId: string | null;

  reset(document: ProjectDocument, saved: boolean): void;
  /** Marks `document` (default: the current one) as what is on disk. */
  markSaved(document?: ProjectDocument): void;
  undo(): void;
  redo(): void;
  selectTrack(id: string | null): void;
  /** Returns the new track's id. */
  addTrack(input: tracks.NewTrackInput): string;
  /** Adds several tracks as one undo step and selects the first. */
  addTracks(inputs: tracks.NewTrackInput[]): string[];
  duplicateTrack(id: string, name: string): string;
  renameTrack(id: string, name: string): void;
  setTrackColor(id: string, color: string): void;
  setTrackMedia(id: string, mediaPath: string | null): void;
  setVideoSlot(id: string, slot: VideoSlot, path: string | null): void;
  setVideoOffset(id: string, slot: VideoSlot, seconds: number): void;
  setVideoHidden(id: string, slot: VideoSlot, hidden: boolean): void;
  setSlotGain(id: string, slot: MediaSlot, db: number): void;
  setSlotMuted(id: string, slot: VideoSlot, muted: boolean): void;
  moveTrack(id: string, toIndex: number): void;
  removeTrack(id: string): void;
  setTrackTiming(id: string, timing: tracks.TrackTiming): void;
  setTrackEndOfTrack(id: string, value: EndOfTrack | null): void;
  setTrackLtcChannels(id: string, channels: readonly number[]): void;
  /** Rate, offset and the channels set aside for several tracks, as one undo step. */
  applyLtcFromFiles(specs: readonly tracks.LtcApply[]): void;
  /** Several changes as one undo step. */
  change(edit: (document: ProjectDocument) => ProjectDocument): void;

  selectCues(ids: string[], anchorId?: string | null): void;
  /** Returns the new type's id, or null when the name is refused. */
  addCueType(name: string): string | null;
  renameCueType(id: string, name: string): void;
  setCueTypeColor(id: string, color: string): void;
  moveCueType(id: string, toIndex: number): void;
  /** Per track it changes `trackId` only, and nothing when that is null; project wide, all. */
  setCueTypeShown(trackId: string | null, typeId: string, shown: boolean): void;
  setCueTypeVisibility(mode: CueTypeVisibility): void;
  resetToUsedTypes(): void;
  copyTypeVisibilityToAllTracks(trackId: string): void;
  setCueTypeLocked(id: string, locked: boolean): void;
  removeCueType(id: string): void;
  /** Returns how many types were added. */
  addTemplateTypes(types: readonly { name: string; color: string }[]): number;
  addCues(cues: readonly cues.NewCue[]): string[];
  moveCues(ids: readonly string[], deltaFrames: number, maxFrame: number | null): void;
  copyCues(
    ids: readonly string[],
    deltaFrames: number,
    maxFrame: number | null,
  ): { ids: string[]; skipped: number };
  removeCues(ids: readonly string[]): void;
  updateCue(id: string, patch: cues.CuePatch): void;
  /** False, with nothing written, when the series runs past the largest cue number. */
  renumberCues(idsInOrder: readonly string[], start: string, step: string): boolean;
  setCueTrigger(ids: readonly string[], kind: TriggerKind | null): void;
  setCueType(ids: readonly string[], typeId: string): void;
  setCueTriggerDelay(ids: readonly string[], seconds: number): void;
  /** The OSC message and the command text of a cue; a text over 512 characters is refused. */
  setCueOsc(id: string, text: string): void;
  setCueCommand(id: string, text: string): void;
  /** The message the cues of a type send when their own is empty. */
  setCueTypeOsc(id: string, text: string): void;
  /** Adds the mapped cues and any new types as one undo step; returns the new cue ids. */
  importCues(result: ImportResult, mapping: ImportMapping): string[];
  copyClip(ids: readonly string[]): cues.CueClip | null;
  pasteClip(
    clip: cues.CueClip,
    trackId: string,
    atFrame: number,
    maxFrame: number | null,
    solo?: readonly string[] | null,
  ): { ids: string[]; skipped: number };
}

interface Selection {
  trackId: string | null;
  cueIds: readonly string[];
  anchorId: string | null;
}

function selectable(document: ProjectDocument, trackId: string | null): Set<string> {
  const hidden = new Set(hiddenTypeIds(document, trackId));
  return new Set(
    document.cues
      .filter((cue) => cue.trackId === trackId && !hidden.has(cue.typeId))
      .map((cue) => cue.id),
  );
}

function cueSelection(document: ProjectDocument, selection: Selection) {
  const allowed = selectable(document, selection.trackId);
  const selectedCueIds = selection.cueIds.filter((id) => allowed.has(id));
  const anchor = selection.anchorId;
  return {
    selectedCueIds,
    cueAnchorId: anchor !== null && selectedCueIds.includes(anchor) ? anchor : null,
  };
}

function derive(history: History<ProjectDocument>, selection: Selection, fallbackIndex = 0) {
  const list = history.present.tracks;
  const stillThere = list.some((track) => track.id === selection.trackId);
  const fallback = list[Math.min(fallbackIndex, list.length - 1)]?.id ?? null;
  const trackId = stillThere ? selection.trackId : fallback;
  return {
    history,
    document: history.present,
    dirty: isDirty(history),
    canUndo: history.past.length > 0,
    canRedo: history.future.length > 0,
    selectedTrackId: trackId,
    ...cueSelection(history.present, { ...selection, trackId }),
  };
}

const NO_SELECTION: Selection = { trackId: null, cueIds: [], anchorId: null };

// Every action that can change the document, with what it returns when show mode refuses it.
// The store wraps exactly these, and the tests walk exactly these, so a new edit has to be listed
// here (a test fails when a store action is in neither this table nor NOT_EDITS).
const REFUSED = {
  undo: () => undefined,
  redo: () => undefined,
  addTrack: () => "",
  addTracks: () => [] as string[],
  duplicateTrack: () => "",
  renameTrack: () => undefined,
  setTrackColor: () => undefined,
  setTrackMedia: () => undefined,
  setVideoSlot: () => undefined,
  setVideoOffset: () => undefined,
  setVideoHidden: () => undefined,
  setSlotGain: () => undefined,
  setSlotMuted: () => undefined,
  moveTrack: () => undefined,
  removeTrack: () => undefined,
  setTrackTiming: () => undefined,
  setTrackEndOfTrack: () => undefined,
  setTrackLtcChannels: () => undefined,
  applyLtcFromFiles: () => undefined,
  change: () => undefined,
  addCueType: () => null,
  renameCueType: () => undefined,
  setCueTypeColor: () => undefined,
  moveCueType: () => undefined,
  setCueTypeShown: () => undefined,
  setCueTypeVisibility: () => undefined,
  resetToUsedTypes: () => undefined,
  copyTypeVisibilityToAllTracks: () => undefined,
  setCueTypeLocked: () => undefined,
  removeCueType: () => undefined,
  addTemplateTypes: () => 0,
  addCues: () => [] as string[],
  moveCues: () => undefined,
  copyCues: () => ({ ids: [] as string[], skipped: 0 }),
  removeCues: () => undefined,
  updateCue: () => undefined,
  renumberCues: () => true,
  setCueTrigger: () => undefined,
  setCueType: () => undefined,
  setCueTriggerDelay: () => undefined,
  setCueOsc: () => undefined,
  setCueCommand: () => undefined,
  setCueTypeOsc: () => undefined,
  importCues: () => [] as string[],
  pasteClip: () => ({ ids: [] as string[], skipped: 0 }),
} satisfies Partial<Record<keyof DocumentState, () => unknown>>;

export type EditAction = keyof typeof REFUSED;
export const EDIT_ACTIONS = Object.keys(REFUSED) as EditAction[];

/** Actions show mode leaves alone: selection, copying, and opening or closing a project. */
export const NOT_EDITS = ["reset", "markSaved", "selectTrack", "selectCues", "copyClip"] as const;

export const useDocument = create<DocumentState>((set, get) => {
  const actions = build(set, get);
  const guarded: Record<string, unknown> = { ...actions };
  for (const name of EDIT_ACTIONS) {
    const run = actions[name] as (...args: unknown[]) => unknown;
    guarded[name] = (...args: unknown[]) => (editsLocked() ? REFUSED[name]() : run(...args));
  }
  return guarded as unknown as DocumentState;
});

type SetState = StoreApi<DocumentState>["setState"];

function build(set: SetState, get: () => DocumentState): DocumentState {
  const edit = (change: (document: ProjectDocument) => ProjectDocument) => {
    const { history, selectedTrackId } = get();
    const index = history.present.tracks.findIndex((track) => track.id === selectedTrackId);
    const next = resolveFollowers(history.present, change(history.present));
    set(derive(apply(history, next), selection(), Math.max(index, 0)));
  };
  const selection = (): Selection => {
    const { selectedTrackId, selectedCueIds, cueAnchorId } = get();
    return { trackId: selectedTrackId, cueIds: selectedCueIds, anchorId: cueAnchorId };
  };
  // A new track hides what the selected one hides.
  const hiddenForNewTrack = () => {
    const { document, selectedTrackId } = get();
    return document.cueTypeVisibility === "perTrack"
      ? hiddenTypeIds(document, selectedTrackId)
      : [];
  };
  // For edits that hand something back besides the new document.
  function editWith<R extends { doc: ProjectDocument }>(run: (document: ProjectDocument) => R): R {
    const result = run(get().document);
    edit(() => result.doc);
    return result;
  }

  return {
    ...derive(createHistory(newProject(newId), false), NO_SELECTION),

    // What was opened is placed once, and that is what counts as saved.
    reset: (document, saved) => {
      const whole = visibility.withVisibilityFields(withOscFields(document));
      set(derive(createHistory(resolveFollowers(whole, whole), saved), NO_SELECTION));
    },
    markSaved: (document) => {
      const { history } = get();
      const saved = document ? { ...history, savedPresent: document } : markSaved(history);
      set(derive(saved, selection()));
    },
    undo: () => set(derive(undo(get().history), selection())),
    redo: () => set(derive(redo(get().history), selection())),
    selectTrack: (id) => {
      if (id === get().selectedTrackId) return;
      set({ selectedTrackId: id, selectedCueIds: [], cueAnchorId: null });
    },

    addTrack: (input) => {
      const hidden = hiddenForNewTrack();
      edit((document) => tracks.addTrack(document, input, newId, hidden));
      const added = get().document.tracks.at(-1)?.id ?? "";
      get().selectTrack(added);
      return added;
    },
    addTracks: (inputs) => {
      const before = get().document.tracks.length;
      const hidden = hiddenForNewTrack();
      edit((document) =>
        inputs.reduce((next, input) => tracks.addTrack(next, input, newId, hidden), document),
      );
      const added = get()
        .document.tracks.slice(before)
        .map((track) => track.id);
      if (added[0]) get().selectTrack(added[0]);
      return added;
    },
    duplicateTrack: (id, name) => {
      const { id: copy } = editWith((document) => tracks.duplicateTrack(document, id, name, newId));
      get().selectTrack(copy);
      return copy;
    },
    renameTrack: (id, name) => edit((document) => tracks.renameTrack(document, id, name)),
    setTrackColor: (id, color) => edit((document) => tracks.setTrackColor(document, id, color)),
    setTrackMedia: (id, path) => edit((document) => tracks.setTrackMedia(document, id, path)),
    setVideoSlot: (id, slot, path) =>
      edit((document) => tracks.setVideoSlot(document, id, slot, path)),
    setVideoOffset: (id, slot, seconds) =>
      edit((document) => tracks.setVideoOffset(document, id, slot, seconds)),
    setVideoHidden: (id, slot, hidden) =>
      edit((document) => tracks.setVideoHidden(document, id, slot, hidden)),
    setSlotGain: (id, slot, db) => edit((document) => tracks.setSlotGain(document, id, slot, db)),
    setSlotMuted: (id, slot, muted) =>
      edit((document) => tracks.setSlotMuted(document, id, slot, muted)),
    moveTrack: (id, toIndex) => edit((document) => tracks.moveTrack(document, id, toIndex)),
    removeTrack: (id) => edit((document) => tracks.removeTrack(document, id)),
    setTrackTiming: (id, timing) => edit((document) => tracks.setTrackTiming(document, id, timing)),
    setTrackLtcChannels: (id, channels) =>
      edit((document) => tracks.setTrackLtcChannels(document, id, channels)),
    applyLtcFromFiles: (specs) => edit((document) => tracks.applyLtcFromFiles(document, specs)),
    setTrackEndOfTrack: (id, value) =>
      edit((document) => tracks.setTrackEndOfTrack(document, id, value)),
    change: edit,

    selectCues: (ids, anchorId = null) =>
      set(cueSelection(get().document, { trackId: get().selectedTrackId, cueIds: ids, anchorId })),
    addCueType: (name) => {
      const id = newId();
      const before = get().document;
      edit((document) => cueTypes.addCueType(document, name, () => id));
      return get().document === before ? null : id;
    },
    renameCueType: (id, name) => edit((document) => cueTypes.renameCueType(document, id, name)),
    setCueTypeColor: (id, color) =>
      edit((document) => cueTypes.setCueTypeColor(document, id, color)),
    moveCueType: (id, toIndex) => edit((document) => cueTypes.moveCueType(document, id, toIndex)),
    setCueTypeShown: (trackId, typeId, shown) =>
      edit((document) => visibility.setCueTypeShown(document, trackId, typeId, shown)),
    setCueTypeVisibility: (mode) =>
      edit((document) => visibility.setCueTypeVisibility(document, mode)),
    resetToUsedTypes: () => edit(visibility.resetToUsedTypes),
    copyTypeVisibilityToAllTracks: (trackId) =>
      edit((document) => visibility.copyTypeVisibility(document, trackId)),
    setCueTypeLocked: (id, locked) =>
      edit((document) => cueTypes.setCueTypeLocked(document, id, locked)),
    removeCueType: (id) => edit((document) => cueTypes.removeCueType(document, id)),
    addTemplateTypes: (types) =>
      editWith((document) => cueTypes.addTemplateTypes(document, types, newId)).added,
    addCues: (added) => editWith((document) => cues.addCues(document, added, newId)).ids,
    moveCues: (ids, delta, maxFrame) =>
      edit((document) => cues.moveCues(document, ids, delta, maxFrame)),
    copyCues: (copied, delta, maxFrame) => {
      const { ids, skipped } = editWith((document) =>
        cues.copyCues(document, copied, delta, maxFrame, newId),
      );
      return { ids, skipped };
    },
    removeCues: (ids) => edit((document) => cues.removeCues(document, ids)),
    updateCue: (id, patch) => edit((document) => cues.updateCue(document, id, patch)),
    renumberCues: (ids, start, step) =>
      editWith((document) => cues.renumberCues(document, ids, start, step)).fits,
    setCueTrigger: (ids, kind) => edit((document) => cues.setCueTrigger(document, ids, kind)),
    setCueType: (ids, typeId) => edit((document) => cues.setCueType(document, ids, typeId)),
    setCueTriggerDelay: (ids, seconds) =>
      edit((document) => cues.setCueTriggerDelay(document, ids, seconds)),
    setCueOsc: (id, text) => edit((document) => cues.setCueOsc(document, id, text)),
    setCueCommand: (id, text) => edit((document) => cues.setCueCommand(document, id, text)),
    setCueTypeOsc: (id, text) => edit((document) => cueTypes.setCueTypeOsc(document, id, text)),
    importCues: (result, mapping) =>
      editWith((document) => applyImport(document, result, mapping, newId)).ids,
    copyClip: (ids) => cues.clipFromCues(get().document, ids),
    pasteClip: (clip, trackId, atFrame, maxFrame, solo = null) => {
      const { ids, skipped } = editWith((document) =>
        cues.pasteClip(document, clip, trackId, atFrame, maxFrame, newId, solo),
      );
      return { ids, skipped };
    },
  };
}
