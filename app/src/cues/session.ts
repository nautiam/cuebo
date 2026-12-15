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

useDocument.subscribe((state, previous) => {
  if (state.selectedTrackId !== previous.selectedTrackId) exitSolo();
});
useUi.subscribe((state, previous) => {
  if (state.cueTypesOpen && !previous.cueTypesOpen) exitSolo();
});
