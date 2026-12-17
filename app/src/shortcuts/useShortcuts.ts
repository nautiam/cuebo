import { useEffect } from "react";
import { useServices } from "../services";
import { useSettings } from "../settings/store";
import { runAction } from "./actions";
import { effectiveKeymap } from "./bindings";
import { type Action, allowsRepeat, matchAction } from "./keymap";
import { isMac as onMac } from "./platform";

/** The macOS menu items the page carries out; the others the system does itself. */
export const MENU_ACTIONS: Readonly<Record<string, Action>> = {
  importCues: "importCues",
  exportCues: "exportCues",
  saveTemplate: "saveTemplate",
  loadTemplate: "loadTemplate",
  editAllTracks: "editAllTracks",
  togglePerTrackVisibility: "togglePerTrackVisibility",
  resetToUsedTypes: "resetToUsedTypes",
  copyTypeVisibilityToAllTracks: "copyTypeVisibilityToAllTracks",
  toggleNoteOverlay: "toggleNoteOverlay",
  toggleLineUp: "toggleLineUp",
  toggleVideoWindow: "toggleVideoWindow",
};

export function useShortcuts(): void {
  const { transport, lifecycle, backend } = useServices();
  useEffect(
    () =>
      backend.onMenuItem((id) => {
        const action = MENU_ACTIONS[id];
        // As a key would: a dialog keeps the window to itself.
        if (action && !document.querySelector('[aria-modal="true"]')) {
          runAction(action, { transport, lifecycle });
        }
      }),
    [backend, transport, lifecycle],
  );
  useEffect(() => {
    const isMac = onMac();
    let spaceTaken = false;
    const onKeyDown = (event: KeyboardEvent) => {
      // Read each time, so that a key changed in Settings works from the next press.
      const keymap = effectiveKeymap(useSettings.getState().settings.shortcuts.bindings);
      const action = matchAction(event, keymap, isMac);
      // A dialog keeps the keyboard to itself.
      if (!action || document.querySelector('[aria-modal="true"]')) return;
      event.preventDefault();
      spaceTaken = event.key === " ";
      if (event.repeat && !allowsRepeat(action)) return;
      runAction(action, { transport, lifecycle });
    };
    // Some engines press a focused button on the release of Space, not on the press.
    const onKeyUp = (event: KeyboardEvent) => {
      if (event.key === " " && spaceTaken) event.preventDefault();
      spaceTaken = false;
    };
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("keyup", onKeyUp);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("keyup", onKeyUp);
    };
  }, [transport, lifecycle]);
}
