import { create } from "zustand";
import type { Cue, ProjectDocument } from "../backend/port";
import { currentCueIndex, trackCues } from "../document/cueQueries";
import { foldText, hasLineBreak } from "../document/cueText";
import { useDocument } from "../document/store";
import { useUi } from "../panels/ui";
import type { Services } from "../services";
import { useSettings } from "../settings/store";
import { editsLocked } from "../show/showMode";
import type { Transport } from "../transport/port";

export type CueCell =
  | "time"
  | "type"
  | "label"
  | "number"
  | "fade"
  | "note"
  | "trigger"
  | "trigDelay"
  | "osc"
  | "command";

interface CueSessionState {
  /** null when not in solo; an empty list is solo with nothing chosen. */
  solo: string[] | null;
  /** `box` when the typing is in the details box under the list, not in a cell. */
  editing: { cueId: string; cell: CueCell; box?: true } | null;
  /** The text the cue list is searched for; null when the search box is closed. */
  search: string | null;
  /** Counts the requests to put the keyboard in the search box. */
  searchAsked: number;
}

/** What a person is doing with cues right now; never saved and outside undo. */
export const useCueSession = create<CueSessionState>(() => ({
  solo: null,
  editing: null,
  search: null,
  searchAsked: 0,
}));

const folded = (search: string | null) => foldText(search?.trim() ?? "");

const holds = (cue: Cue, wanted: string) =>
  [cue.label, cue.note, cue.number ?? ""].some((text) => foldText(text).includes(wanted));

/** The cues the cue list shows: the track's listed cues holding the searched text. */
export function tableCues(
  document: ProjectDocument,
  trackId: string | null,
  solo: string[] | null,
  search: string | null,
): readonly Cue[] {
  const cues = trackCues(document, trackId, solo);
  const wanted = folded(search);
  return wanted === "" ? cues : cues.filter((cue) => holds(cue, wanted));
}

/** The cues the cue list shows now. */
export function shownCues(): readonly Cue[] {
  const { document, selectedTrackId } = useDocument.getState();
  const { solo, search } = useCueSession.getState();
  return tableCues(document, selectedTrackId, solo, search);
}

/** Opens the search box of the cue list, or goes back to it, keeping its text. */
export function findCue(): void {
  useCueSession.setState((state) => ({
    search: state.search ?? "",
    searchAsked: state.searchAsked + 1,
  }));
}

export function toggleSolo(typeId: string): void {
  const { solo } = useCueSession.getState();
  if (solo === null) {
    useCueSession.setState({ solo: [typeId] });
  } else if (solo.includes(typeId)) {
    const rest = solo.filter((id) => id !== typeId);
    useCueSession.setState({ solo: rest.length > 0 ? rest : null });
  } else {
    useCueSession.setState({ solo: [...solo, typeId] });
  }
}

export function clearSolo(): void {
  useCueSession.setState({ solo: [] });
}

export function exitSolo(): void {
  useCueSession.setState({ solo: null });
}

// The cell must be on screen: a listed cue of an unlocked type, in a shown column. The details
// box shows the label and note of a listed cue the search may hide.
function canEdit(cueId: string, cell: CueCell, box = false, cues = shownCues()): boolean {
  if (editsLocked()) return false;
  const { document, selectedTrackId } = useDocument.getState();
  const listed = box ? trackCues(document, selectedTrackId, useCueSession.getState().solo) : cues;
  const cue = listed.find((candidate) => candidate.id === cueId);
  if (!cue || document.cueTypes.find((type) => type.id === cue.typeId)?.locked) return false;
  if (box) return cell === "label" || cell === "note";
  // A TC cue has no delay to type; a follow-on cue's time comes from the cue it follows.
  if (cell === "trigDelay" && cue.trigger === null) return false;
  if (cell === "time") return cue.trigger === null;
  // A one-line input would flatten the note: it is edited in the details box instead.
  if (cell === "note" && hasLineBreak(cue.note)) return false;
  const { columns } = useSettings.getState().settings.cues;
  const column = cell === "trigDelay" ? "trigger" : cell;
  return (
    cell === "label" || cell === "type" || columns.some((one) => one.id === column && one.shown)
  );
}

let pausedFor: Transport | null = null;

function resume(): void {
  const transport = pausedFor;
  pausedFor = null;
  if (transport?.getState().status === "paused") transport.play();
}

/**
 * Opens a cell, or with `box` a field of the details box, for typing; pauses playback if the
 * settings say so. A search that hides the cell's cue is cleared first. False when it cannot open.
 */
export function beginEdit(
  cueId: string,
  cell: CueCell,
  reach: Pick<Services, "transport">,
  box = false,
): boolean {
  if (!canEdit(cueId, cell, box)) {
    const { document, selectedTrackId } = useDocument.getState();
    const unsearched = trackCues(document, selectedTrackId, useCueSession.getState().solo);
    if (useCueSession.getState().search === null || !canEdit(cueId, cell, box, unsearched)) {
      return false;
    }
    useCueSession.setState({ search: null });
  }
  const { transport } = reach;
  const pause = useSettings.getState().settings.cues.pauseWhileLabelling;
  if (pause && transport.getState().status === "playing") {
    transport.pause();
    pausedFor = transport;
  }
  useCueSession.setState({ editing: box ? { cueId, cell, box } : { cueId, cell } });
  return true;
}

/** Closes the cell; plays again only if beginEdit was what paused it. */
export function endEdit(reach: Pick<Services, "transport">): void {
  if (pausedFor !== reach.transport) pausedFor = null;
  useCueSession.setState({ editing: null });
}

/** The one selected cue if exactly one is, else the cue at or before `frame`. */
export function activeCue(cues: readonly Cue[], frame: number): Cue | undefined {
  const selected = useDocument.getState().selectedCueIds;
  const only = selected.length === 1 ? cues.find((cue) => cue.id === selected[0]) : undefined;
  return only ?? cues[currentCueIndex(cues, frame)];
}

function dropStaleEdit(): void {
  const { editing } = useCueSession.getState();
  if (editing && !canEdit(editing.cueId, editing.cell, editing.box)) {
    useCueSession.setState({ editing: null });
  }
}

// Cues of types out of solo are not shown, so they must not stay selected either.
function trimSelection(): void {
  const { solo } = useCueSession.getState();
  if (solo === null) return;
  const store = useDocument.getState();
  const typeOf = new Map(store.document.cues.map((cue) => [cue.id, cue.typeId]));
  const kept = store.selectedCueIds.filter((id) => solo.includes(typeOf.get(id) ?? ""));
  if (kept.length !== store.selectedCueIds.length) store.selectCues(kept, store.cueAnchorId);
}

// A selected cue the search hides would still be deleted, cut or moved. One picked on the
// waveform is left alone; `before` limits the drop to cues an edit just took out of the search.
function trimToSearch(before?: ProjectDocument): void {
  const wanted = folded(useCueSession.getState().search);
  const store = useDocument.getState();
  if (wanted === "" || store.selectedCueIds.length === 0) return;
  // The details box keeps the one cue it shows.
  if (before && store.selectedCueIds.length === 1) return;
  const was = new Map(before?.cues.map((cue) => [cue.id, cue]));
  const now = new Map(store.document.cues.map((cue) => [cue.id, cue]));
  const kept = store.selectedCueIds.filter((id) => {
    const cue = now.get(id);
    if (!cue || holds(cue, wanted)) return true;
    const old = was.get(id);
    return before !== undefined && !(old && holds(old, wanted));
  });
  if (kept.length !== store.selectedCueIds.length) store.selectCues(kept, store.cueAnchorId);
}

function dropMissingTypes(): void {
  const { solo } = useCueSession.getState();
  if (!solo || solo.length === 0) return;
  const types = new Set(useDocument.getState().document.cueTypes.map((type) => type.id));
  const left = solo.filter((id) => types.has(id));
  if (left.length < solo.length) useCueSession.setState({ solo: left.length > 0 ? left : null });
}

useCueSession.subscribe((state, previous) => {
  if (state.solo !== previous.solo) {
    trimSelection();
    dropStaleEdit();
  }
  if (state.search !== previous.search) {
    trimToSearch();
    dropStaleEdit();
  }
  if (previous.editing && !state.editing) resume();
});
useDocument.subscribe((state, previous) => {
  if (state.selectedTrackId !== previous.selectedTrackId) exitSolo();
  if (state.document.cueTypes !== previous.document.cueTypes) dropMissingTypes();
  if (state.selectedCueIds !== previous.selectedCueIds) trimSelection();
  if (state.document !== previous.document) trimToSearch(previous.document);
  if (state.document !== previous.document || state.selectedTrackId !== previous.selectedTrackId) {
    dropStaleEdit();
  }
});
useSettings.subscribe((state, previous) => {
  if (state.settings.cues.columns !== previous.settings.cues.columns) dropStaleEdit();
});
useUi.subscribe((state, previous) => {
  if (state.cueTypesOpen && !previous.cueTypesOpen) exitSolo();
});
