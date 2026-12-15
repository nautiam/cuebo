export type Action =
  | "playPause"
  | "nudgeBackSmall"
  | "nudgeForwardSmall"
  | "nudgeBackMedium"
  | "nudgeForwardMedium"
  | "nudgeBackLarge"
  | "nudgeForwardLarge"
  | "toTrackStart"
  | "previousTrack"
  | "nextTrack"
  | "toggleReturnToStart"
  | "newTrack"
  | "openProject"
  | "save"
  | "saveAs"
  | "editTrack"
  | "openSettings"
  | "undo"
  | "redo";

// "Mod" is Cmd on macOS and Ctrl elsewhere. A "Ctrl" binding exists only off macOS.
// Punctuation is written as the character typed, whatever Shift did to produce it.
export const DEFAULT_KEYMAP: Record<Action, string[]> = {
  playPause: ["Space"],
  nudgeBackSmall: ["ArrowLeft"],
  nudgeForwardSmall: ["ArrowRight"],
  nudgeBackMedium: ["Shift+ArrowLeft"],
  nudgeForwardMedium: ["Shift+ArrowRight"],
  nudgeBackLarge: ["Mod+ArrowLeft"],
  nudgeForwardLarge: ["Mod+ArrowRight"],
  toTrackStart: [","],
  previousTrack: ["<"],
  nextTrack: [">"],
  toggleReturnToStart: ["R"],
  newTrack: ["Mod+N"],
  openProject: ["Mod+O"],
  save: ["Mod+S"],
  saveAs: ["Mod+Shift+S"],
  editTrack: ["Mod+E"],
  openSettings: ["Mod+,"],
  undo: ["Mod+Z"],
  redo: ["Mod+Shift+Z", "Ctrl+Y"],
};

const NOT_TEXT = new Set([
  "button",
  "checkbox",
  "color",
  "file",
  "image",
  "radio",
  "range",
  "reset",
  "submit",
]);

function takesText(target: EventTarget | null): boolean {
  if (target instanceof HTMLInputElement) return !NOT_TEXT.has(target.type);
  if (target instanceof HTMLTextAreaElement || target instanceof HTMLSelectElement) return true;
  return target instanceof HTMLElement && target.isContentEditable;
}

// In a text field these mean undo typing and move the caret.
const TEXT_EDITING: ReadonlySet<Action> = new Set([
  "undo",
  "redo",
  "nudgeBackLarge",
  "nudgeForwardLarge",
]);

function pressed(event: KeyboardEvent, isMac: boolean): string | null {
  const mod = isMac ? event.metaKey : event.ctrlKey;
  const otherModifier = isMac ? event.ctrlKey : event.metaKey;
  if (event.altKey || otherModifier) return null;
  const { key } = event;
  const single = key.length === 1 && key !== " ";
  const punctuation = single && key.toUpperCase() === key.toLowerCase();
  const name = key === " " ? "Space" : single ? key.toUpperCase() : key;
  return `${mod ? "Mod+" : ""}${event.shiftKey && !punctuation ? "Shift+" : ""}${name}`;
}

export function matchAction(
  event: KeyboardEvent,
  keymap: Record<Action, string[]>,
  isMac: boolean,
): Action | null {
  const combo = pressed(event, isMac);
  if (!combo) return null;
  const typing = takesText(event.target);
  for (const action of Object.keys(keymap) as Action[]) {
    const bound = keymap[action].some((binding) =>
      binding.startsWith("Ctrl+")
        ? !isMac && `Mod+${binding.slice(5)}` === combo
        : binding === combo,
    );
    if (!bound) continue;
    if (typing && (!combo.startsWith("Mod+") || TEXT_EDITING.has(action))) return null;
    return action;
  }
  return null;
}
