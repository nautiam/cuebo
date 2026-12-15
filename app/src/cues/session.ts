import { create } from "zustand";
import { useDocument } from "../document/store";
import { useUi } from "../panels/ui";

export type CueCell = "label" | "number" | "fade" | "note";

interface CueSessionState {
  /** null when not in solo; an empty list is solo with nothing chosen. */
  solo: string[] | null;
  editing: { cueId: string; cell: CueCell } | null;
}

/** What a person is doing with cues right now; never saved and outside undo. */
export const useCueSession = create<CueSessionState>(() => ({ solo: null, editing: null }));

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

// Cues of types out of solo are not shown, so they must not stay selected either.
function trimSelection(): void {
  const { solo } = useCueSession.getState();
  if (solo === null) return;
  const store = useDocument.getState();
  const typeOf = new Map(store.document.cues.map((cue) => [cue.id, cue.typeId]));
  const kept = store.selectedCueIds.filter((id) => solo.includes(typeOf.get(id) ?? ""));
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
  if (state.solo !== previous.solo) trimSelection();
});
useDocument.subscribe((state, previous) => {
  if (state.selectedTrackId !== previous.selectedTrackId) exitSolo();
  if (state.document.cueTypes !== previous.document.cueTypes) dropMissingTypes();
  if (state.selectedCueIds !== previous.selectedCueIds) trimSelection();
});
useUi.subscribe((state, previous) => {
  if (state.cueTypesOpen && !previous.cueTypesOpen) exitSolo();
});
