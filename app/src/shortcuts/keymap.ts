import { isMac } from "./platform";

export type Action =
  | "playPause"
  | "nudgeBackSmall"
  | "nudgeForwardSmall"
  | "nudgeBackMedium"
  | "nudgeForwardMedium"
  | "nudgeBackLarge"
  | "nudgeForwardLarge"
  | "toTrackStart"
  | "toTrackEnd"
  | "setLoopStart"
  | "setLoopEnd"
  | "toggleLoop"
  | "previousTrack"
  | "nextTrack"
  | "toggleReturnToStart"
  | "toggleShowMode"
  | "toggleVideoWindow"
  | "toggleLineUp"
  | "toggleNoteOverlay"
  | "openLogFolder"
  | "newTrack"
  | "openProject"
  | "save"
  | "saveAs"
  | "importCues"
  | "exportCues"
  | "saveTemplate"
  | "loadTemplate"
  | "editTrack"
  | "editAllTracks"
  | "togglePerTrackVisibility"
  | "resetToUsedTypes"
  | "copyTypeVisibilityToAllTracks"
  | "openSettings"
  | "openAudioSettings"
  | "undo"
  | "redo"
  | "previousCue"
  | "nextCue"
  | "snapCuesToPlayhead"
  | "labelCue"
  | "fadeCue"
  | DropAction
  | "deleteCues"
  | "selectAllCues"
  | "goToCue"
  | "findCue"
  | "toggleBreakdown"
  | "toggleLabelOnCreate"
  | "togglePauseWhileLabelling"
  | "nudgeCuesBackSmall"
  | "nudgeCuesForwardSmall"
  | "nudgeCuesBackMedium"
  | "nudgeCuesForwardMedium"
  | "nudgeCuesBackLarge"
  | "nudgeCuesForwardLarge";

export type DropAction =
  | "dropCue1"
  | "dropCue2"
  | "dropCue3"
  | "dropCue4"
  | "dropCue5"
  | "dropCue6"
  | "dropCue7"
  | "dropCue8"
  | "dropCue9"
  | "dropCue10";

/**
 * What joins Mod for the big cue moves and the two labelling switches: Option on macOS, Shift on
 * Windows and Linux, where Ctrl+Alt is AltGr on many layouts and desktops take Ctrl+Alt+arrows.
 */
export const modPlus = (mac: boolean): string => (mac ? "Mod+Alt+" : "Mod+Shift+");

// "Mod" is Cmd on macOS and Ctrl elsewhere. A "Ctrl" binding exists only off macOS.
// Punctuation is written as the character typed, whatever Shift did to produce it (the US one
// where a layout of another script types a letter on that key).
export function defaultKeymap(mac: boolean): Record<Action, string[]> {
  const plus = modPlus(mac);
  return {
    playPause: ["Space"],
    nudgeBackSmall: ["ArrowLeft"],
    nudgeForwardSmall: ["ArrowRight"],
    nudgeBackMedium: ["Shift+ArrowLeft"],
    nudgeForwardMedium: ["Shift+ArrowRight"],
    nudgeBackLarge: ["Mod+ArrowLeft"],
    nudgeForwardLarge: ["Mod+ArrowRight"],
    toTrackStart: [","],
    toTrackEnd: ["."],
    setLoopStart: ["["],
    setLoopEnd: ["]"],
    toggleLoop: ["\\"],
    previousTrack: ["<"],
    nextTrack: [">"],
    toggleReturnToStart: ["R"],
    toggleShowMode: [],
    toggleVideoWindow: [],
    toggleLineUp: ["Mod+L"],
    toggleNoteOverlay: [],
    openLogFolder: [],
    newTrack: ["Mod+N"],
    openProject: ["Mod+O"],
    save: ["Mod+S"],
    saveAs: ["Mod+Shift+S"],
    importCues: ["Mod+Shift+I"],
    exportCues: ["Mod+Shift+E"],
    saveTemplate: [],
    loadTemplate: [],
    editTrack: ["Mod+E"],
    // As in CuePoints, which names the command but gives it no key.
    editAllTracks: [],
    togglePerTrackVisibility: [],
    resetToUsedTypes: [],
    copyTypeVisibilityToAllTracks: [],
    openSettings: ["Mod+,"],
    // Mod+Shift+, as typed: Shift turns the comma into "<".
    openAudioSettings: ["Mod+<"],
    undo: ["Mod+Z"],
    redo: ["Mod+Shift+Z", "Ctrl+Y"],
    previousCue: ["ArrowUp"],
    nextCue: ["ArrowDown"],
    snapCuesToPlayhead: ["S"],
    labelCue: ["L"],
    fadeCue: ["F"],
    dropCue1: ["1"],
    dropCue2: ["2"],
    dropCue3: ["3"],
    dropCue4: ["4"],
    dropCue5: ["5"],
    dropCue6: ["6"],
    dropCue7: ["7"],
    dropCue8: ["8"],
    dropCue9: ["9"],
    dropCue10: ["0"],
    deleteCues: ["Delete", "Backspace"],
    selectAllCues: ["Mod+A"],
    goToCue: ["Mod+G"],
    findCue: ["Mod+F"],
    toggleBreakdown: ["Mod+T"],
    toggleLabelOnCreate: [`${plus}L`],
    togglePauseWhileLabelling: [`${plus}P`],
    nudgeCuesBackSmall: ["Alt+ArrowLeft"],
    nudgeCuesForwardSmall: ["Alt+ArrowRight"],
    nudgeCuesBackMedium: ["Alt+Shift+ArrowLeft"],
    nudgeCuesForwardMedium: ["Alt+Shift+ArrowRight"],
    nudgeCuesBackLarge: [`${plus}ArrowLeft`],
    nudgeCuesForwardLarge: [`${plus}ArrowRight`],
  };
}

export const DEFAULT_KEYMAP: Record<Action, string[]> = defaultKeymap(isMac());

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

export function takesText(target: EventTarget | null): boolean {
  if (target instanceof HTMLInputElement) return !NOT_TEXT.has(target.type);
  if (target instanceof HTMLTextAreaElement || target instanceof HTMLSelectElement) return true;
  return target instanceof HTMLElement && target.isContentEditable;
}

const SLIDER_KEYS = new Set([
  "ArrowLeft",
  "ArrowRight",
  "ArrowUp",
  "ArrowDown",
  "Home",
  "End",
  "PageUp",
  "PageDown",
]);

// The position bar is marked `data-transport-keys`: its keys are the playhead's anyway.
function movesWithKeys(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement) || target.dataset.transportKeys !== undefined) return false;
  if (target instanceof HTMLInputElement && target.type === "range") return true;
  const role = target.getAttribute("role");
  return role === "slider" || role === "spinbutton";
}

// In a text field these mean undo typing and move the caret.
const TEXT_EDITING: ReadonlySet<Action> = new Set([
  "undo",
  "redo",
  "nudgeBackLarge",
  "nudgeForwardLarge",
  "selectAllCues",
  "nudgeCuesBackLarge",
  "nudgeCuesForwardLarge",
]);

const REPEATS: ReadonlySet<Action> = new Set([
  "nudgeBackSmall",
  "nudgeForwardSmall",
  "nudgeBackMedium",
  "nudgeForwardMedium",
  "nudgeBackLarge",
  "nudgeForwardLarge",
  "nudgeCuesBackSmall",
  "nudgeCuesForwardSmall",
  "nudgeCuesBackMedium",
  "nudgeCuesForwardMedium",
  "nudgeCuesBackLarge",
  "nudgeCuesForwardLarge",
  "previousCue",
  "nextCue",
]);

/** Whether holding the key down runs the action again. */
export function allowsRepeat(action: Action): boolean {
  return REPEATS.has(action);
}

// Where the key sits, for when its character does not name it: Alt changes the character (Alt+L
// is "¬" on a Mac), and so does a layout of another script.
function placeName(event: KeyboardEvent): string {
  const letter = /^Key([A-Z])$/.exec(event.code);
  const digit = /^Digit([0-9])$/.exec(event.code);
  return (
    letter?.[1] ?? digit?.[1] ?? (event.key.length === 1 ? event.key.toUpperCase() : event.key)
  );
}

// Latin layouts keep the character printed on the key, and so do characters Latin shares with
// other scripts: the Vietnamese tone marks, and ² or µ that AltGr types on Linux with no Ctrl.
const NON_LATIN = /^(?![\p{scx=Latin}\p{scx=Common}\p{scx=Inherited}0-9])[\p{L}\p{N}\p{M}]$/u;
// What a US keyboard types on each punctuation key, without and with Shift.
const US_PUNCTUATION: Record<string, string> = {
  Comma: ",<",
  Period: ".>",
  BracketLeft: "[{",
  BracketRight: "]}",
  Semicolon: ";:",
  Quote: "'\"",
  Slash: "/?",
  Minus: "-_",
  Equal: "=+",
  Backquote: "`~",
  Backslash: "\\|",
};

function singleName(event: KeyboardEvent): string {
  if (!NON_LATIN.test(event.key)) return event.key.toUpperCase();
  const punctuation = US_PUNCTUATION[event.code];
  return punctuation ? punctuation.charAt(event.shiftKey ? 1 : 0) : placeName(event);
}

/** The combination an event stands for, as the keymap writes it. */
export function comboOf(event: KeyboardEvent, isMac: boolean): string | null {
  const mod = isMac ? event.metaKey : event.ctrlKey;
  const otherModifier = isMac ? event.ctrlKey : event.metaKey;
  if (otherModifier) return null;
  const { key } = event;
  const single = key.length === 1 && key !== " ";
  const name =
    key === " " ? "Space" : event.altKey ? placeName(event) : single ? singleName(event) : key;
  const punctuation = name.length === 1 && name.toUpperCase() === name.toLowerCase();
  const shift = event.shiftKey && !punctuation;
  return `${mod ? "Mod+" : ""}${event.altKey ? "Alt+" : ""}${shift ? "Shift+" : ""}${name}`;
}

export function matchAction(
  event: KeyboardEvent,
  keymap: Record<Action, string[]>,
  isMac: boolean,
): Action | null {
  const combo = comboOf(event, isMac);
  if (!combo) return null;
  // Only the plain key moves a slider; Shift, Mod and Alt combos stay shortcuts.
  if (combo === event.key && SLIDER_KEYS.has(event.key) && movesWithKeys(event.target)) return null;
  const typing = takesText(event.target);
  // AltGr reports Ctrl and Alt on Windows and Linux; in a text field it types a character.
  if (typing && event.getModifierState?.("AltGraph")) return null;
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
