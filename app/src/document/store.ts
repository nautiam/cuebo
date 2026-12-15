import { create } from "zustand";
import { newProject } from "./defaults";
import { apply, createHistory, type History, isDirty, markSaved, redo, undo } from "./history";
import type { ProjectDocument } from "./model";
import * as tracks from "./tracks";

const newId = () => crypto.randomUUID();

interface DocumentState {
  history: History<ProjectDocument>;
  document: ProjectDocument;
  dirty: boolean;
  canUndo: boolean;
  canRedo: boolean;
  selectedTrackId: string | null;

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
  renameTrack(id: string, name: string): void;
  setTrackColor(id: string, color: string): void;
  setTrackMedia(id: string, mediaPath: string | null): void;
  moveTrack(id: string, toIndex: number): void;
  removeTrack(id: string): void;
  setTrackTiming(id: string, timing: tracks.TrackTiming): void;
  /** Several changes as one undo step. */
  change(edit: (document: ProjectDocument) => ProjectDocument): void;
}

function derive(history: History<ProjectDocument>, selected: string | null, fallbackIndex = 0) {
  const list = history.present.tracks;
  const stillThere = list.some((track) => track.id === selected);
  const fallback = list[Math.min(fallbackIndex, list.length - 1)]?.id ?? null;
  return {
    history,
    document: history.present,
    dirty: isDirty(history),
    canUndo: history.past.length > 0,
    canRedo: history.future.length > 0,
    selectedTrackId: stillThere ? selected : fallback,
  };
}

export const useDocument = create<DocumentState>((set, get) => {
  const edit = (change: (document: ProjectDocument) => ProjectDocument) => {
    const { history, selectedTrackId } = get();
    const index = history.present.tracks.findIndex((track) => track.id === selectedTrackId);
    set(derive(apply(history, change(history.present)), selectedTrackId, Math.max(index, 0)));
  };

  return {
    ...derive(createHistory(newProject(newId), false), null),

    reset: (document, saved) => set(derive(createHistory(document, saved), null)),
    markSaved: (document) => {
      const { history, selectedTrackId } = get();
      const saved = document ? { ...history, savedPresent: document } : markSaved(history);
      set(derive(saved, selectedTrackId));
    },
    undo: () => set(derive(undo(get().history), get().selectedTrackId)),
    redo: () => set(derive(redo(get().history), get().selectedTrackId)),
    selectTrack: (id) => set({ selectedTrackId: id }),

    addTrack: (input) => {
      edit((document) => tracks.addTrack(document, input, newId));
      const added = get().document.tracks.at(-1)?.id ?? "";
      set({ selectedTrackId: added });
      return added;
    },
    addTracks: (inputs) => {
      const before = get().document.tracks.length;
      edit((document) =>
        inputs.reduce((next, input) => tracks.addTrack(next, input, newId), document),
      );
      const added = get()
        .document.tracks.slice(before)
        .map((track) => track.id);
      if (added[0]) set({ selectedTrackId: added[0] });
      return added;
    },
    renameTrack: (id, name) => edit((document) => tracks.renameTrack(document, id, name)),
    setTrackColor: (id, color) => edit((document) => tracks.setTrackColor(document, id, color)),
    setTrackMedia: (id, path) => edit((document) => tracks.setTrackMedia(document, id, path)),
    moveTrack: (id, toIndex) => edit((document) => tracks.moveTrack(document, id, toIndex)),
    removeTrack: (id) => edit((document) => tracks.removeTrack(document, id)),
    setTrackTiming: (id, timing) => edit((document) => tracks.setTrackTiming(document, id, timing)),
    change: edit,
  };
});
