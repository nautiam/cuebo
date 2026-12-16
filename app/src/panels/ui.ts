import { create } from "zustand";

export type TrackDialogMode = { kind: "new" } | { kind: "edit"; trackId: string };

interface UiState {
  trackDialog: TrackDialogMode | null;
  relinkTrackId: string | null;
  settingsOpen: boolean;
  /** The section the settings open on; null is the first one. */
  settingsSection: "audioOutput" | null;
  cueTypesOpen: boolean;
  /** Puts the cursor in the new type's name when the Cue Types dialog opens. */
  cueTypesStartNew: boolean;
  goToCueOpen: boolean;
  saveTemplateOpen: boolean;
  loadTemplateOpen: boolean;
  importOpen: boolean;
  exportOpen: boolean;
}

/** Which dialog is open. Kept outside the panels so keyboard shortcuts can open them too. */
export const useUi = create<UiState>(() => ({
  trackDialog: null,
  relinkTrackId: null,
  settingsOpen: false,
  settingsSection: null,
  cueTypesOpen: false,
  cueTypesStartNew: false,
  goToCueOpen: false,
  saveTemplateOpen: false,
  loadTemplateOpen: false,
  importOpen: false,
  exportOpen: false,
}));

export function closeDialogs(): void {
  useUi.setState({
    trackDialog: null,
    relinkTrackId: null,
    settingsOpen: false,
    settingsSection: null,
    cueTypesOpen: false,
    cueTypesStartNew: false,
    goToCueOpen: false,
    saveTemplateOpen: false,
    loadTemplateOpen: false,
    importOpen: false,
    exportOpen: false,
  });
}
