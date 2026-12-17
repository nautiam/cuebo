import { useEffect, useRef } from "react";
import type { MenuCheck, MenuKey } from "../backend/port";
import { useServices } from "../services";
import { useSettings } from "../settings/store";
import { useLineUp } from "../timeline/lineUp";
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
  openLogFolder: "openLogFolder",
  toggleVideoWindow: "toggleVideoWindow",
};

const MENU_NAMED_KEYS = new Set([
  "ArrowUp",
  "ArrowDown",
  "ArrowLeft",
  "ArrowRight",
  "Home",
  "End",
  "PageUp",
  "PageDown",
]);

/**
 * A keymap combination as the shell writes a menu key, or null for none. The shell names keys by
 * where they sit, so a punctuation key, written as the character it types, is left off.
 */
export function menuAccelerator(combo: string | undefined): string | null {
  const parts = combo ? /^(Mod\+)?(Alt\+)?(Shift\+)?(.+)$/.exec(combo) : null;
  const key = parts?.[4] ?? "";
  const known = /^[A-Z0-9]$/.test(key) || /^F([1-9]|1[0-2])$/.test(key) || MENU_NAMED_KEYS.has(key);
  if (!parts || !known) return null;
  return `${parts[1] ? "CmdOrCtrl+" : ""}${parts[2] ?? ""}${parts[3] ?? ""}${key}`;
}

/** What each macOS menu item shows: its action's key in this keymap. */
export function menuKeys(keymap: Record<Action, string[]>): MenuKey[] {
  return Object.entries(MENU_ACTIONS).map(([id, action]) => ({
    id,
    accelerator: menuAccelerator(keymap[action][0]),
  }));
}

export function useShortcuts(): void {
  const { transport, lifecycle, backend } = useServices();
  const bindings = useSettings((state) => state.settings.shortcuts.bindings);
  const sent = useRef<string | null>(null);
  useEffect(() => {
    const items = menuKeys(effectiveKeymap(bindings));
    const text = JSON.stringify(items);
    if (text === sent.current) return;
    sent.current = text;
    backend.setMenuAccelerators(items).catch((reason) => {
      sent.current = null;
      console.error("menu keys", reason);
    });
  }, [backend, bindings]);
  const overlay = useSettings((state) => state.settings.video.notesOverlay.enabled);
  const lineUp = useLineUp((state) => state.on);
  const ticked = useRef<string | null>(null);
  useEffect(() => {
    const items: MenuCheck[] = [
      { id: "toggleNoteOverlay", checked: overlay },
      { id: "toggleLineUp", checked: lineUp },
    ];
    const text = JSON.stringify(items);
    if (text === ticked.current) return;
    ticked.current = text;
    backend.setMenuChecked(items).catch((reason) => {
      ticked.current = null;
      console.error("menu ticks", reason);
    });
  }, [backend, overlay, lineUp]);
  useEffect(
    () =>
      backend.onMenuItem((id) => {
        const action = MENU_ACTIONS[id];
        // As a key would: a dialog keeps the window to itself.
        if (action && !document.querySelector('[aria-modal="true"]')) {
          runAction(action, { transport, lifecycle, backend });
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
      runAction(action, { transport, lifecycle, backend });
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
  }, [transport, lifecycle, backend]);
}
