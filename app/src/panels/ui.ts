import { create } from "zustand";

export type TrackDialogMode = { kind: "new" } | { kind: "edit"; trackId: string };

interface UiState {
  trackDialog: TrackDialogMode | null;
  relinkTrackId: string | null;
  settingsOpen: boolean;
}

/** Which dialog is open. Kept outside the panels so keyboard shortcuts can open them too. */
export const useUi = create<UiState>(() => ({
  trackDialog: null,
  relinkTrackId: null,
  settingsOpen: false,
}));

export function closeDialogs(): void {
  useUi.setState({ trackDialog: null, relinkTrackId: null, settingsOpen: false });
}
