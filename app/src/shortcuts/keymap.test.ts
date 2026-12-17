import { expect, test } from "vitest";
import { type Action, allowsRepeat, DEFAULT_KEYMAP, matchAction } from "./keymap";

interface Held {
  mod?: boolean;
  shift?: boolean;
  alt?: boolean;
}

function press(key: string, held: Held = {}, isMac = false, target: Element = document.body) {
  const event = new KeyboardEvent("keydown", {
    key,
    shiftKey: held.shift ?? false,
    altKey: held.alt ?? false,
    ctrlKey: !isMac && (held.mod ?? false),
    metaKey: isMac && (held.mod ?? false),
    bubbles: true,
  });
  Object.defineProperty(event, "target", { value: target });
  return matchAction(event, DEFAULT_KEYMAP, isMac);
}

test.each<[string, Held, Action]>([
  [" ", {}, "playPause"],
  ["ArrowLeft", {}, "nudgeBackSmall"],
  ["ArrowRight", {}, "nudgeForwardSmall"],
  ["ArrowLeft", { shift: true }, "nudgeBackMedium"],
  ["ArrowRight", { shift: true }, "nudgeForwardMedium"],
  ["ArrowLeft", { mod: true }, "nudgeBackLarge"],
  ["ArrowRight", { mod: true }, "nudgeForwardLarge"],
  [",", {}, "toTrackStart"],
  ["<", { shift: true }, "previousTrack"],
  [">", { shift: true }, "nextTrack"],
  ["<", {}, "previousTrack"],
  ["r", {}, "toggleReturnToStart"],
  ["n", { mod: true }, "newTrack"],
  ["o", { mod: true }, "openProject"],
  ["s", { mod: true }, "save"],
  ["S", { mod: true, shift: true }, "saveAs"],
  ["I", { mod: true, shift: true }, "importCues"],
  ["E", { mod: true, shift: true }, "exportCues"],
  ["e", { mod: true }, "editTrack"],
  [",", { mod: true }, "openSettings"],
  // Shift+, types "<", and the keymap writes punctuation as the character typed.
  ["<", { mod: true, shift: true }, "openAudioSettings"],
  ["z", { mod: true }, "undo"],
  ["Z", { mod: true, shift: true }, "redo"],
  ["ArrowUp", {}, "previousCue"],
  ["ArrowDown", {}, "nextCue"],
  ["s", {}, "snapCuesToPlayhead"],
  ["l", {}, "labelCue"],
  ["f", {}, "fadeCue"],
  ["1", {}, "dropCue1"],
  ["9", {}, "dropCue9"],
  ["0", {}, "dropCue10"],
  ["Delete", {}, "deleteCues"],
  ["Backspace", {}, "deleteCues"],
  ["a", { mod: true }, "selectAllCues"],
  ["g", { mod: true }, "goToCue"],
  ["t", { mod: true }, "toggleBreakdown"],
  ["ArrowLeft", { alt: true }, "nudgeCuesBackSmall"],
  ["ArrowRight", { alt: true }, "nudgeCuesForwardSmall"],
  ["ArrowLeft", { alt: true, shift: true }, "nudgeCuesBackMedium"],
  ["ArrowRight", { alt: true, shift: true }, "nudgeCuesForwardMedium"],
  ["ArrowLeft", { mod: true, alt: true }, "nudgeCuesBackLarge"],
  ["ArrowRight", { mod: true, alt: true }, "nudgeCuesForwardLarge"],
])("%s %o → %s", (key, held, action) => {
  expect(press(key, held, false)).toBe(action);
  expect(press(key, held, true)).toBe(action);
});

test("keys with no binding match nothing", () => {
  expect(press("q")).toBeNull();
  expect(press("S", { shift: true })).toBeNull();
  expect(press("R", { shift: true })).toBeNull();
  expect(press(" ", { alt: true })).toBeNull();
  expect(press("ArrowRight", { mod: true, shift: true })).toBeNull();
});

test("Mod is Cmd on macOS and Ctrl elsewhere", () => {
  const ctrlS = new KeyboardEvent("keydown", { key: "s", ctrlKey: true });
  const cmdS = new KeyboardEvent("keydown", { key: "s", metaKey: true });
  expect(matchAction(ctrlS, DEFAULT_KEYMAP, true)).toBeNull();
  expect(matchAction(cmdS, DEFAULT_KEYMAP, true)).toBe("save");
  expect(matchAction(ctrlS, DEFAULT_KEYMAP, false)).toBe("save");
  expect(matchAction(cmdS, DEFAULT_KEYMAP, false)).toBeNull();
});

test("Ctrl+Y redoes only off macOS", () => {
  const ctrlY = new KeyboardEvent("keydown", { key: "y", ctrlKey: true });
  const cmdY = new KeyboardEvent("keydown", { key: "y", metaKey: true });
  expect(matchAction(ctrlY, DEFAULT_KEYMAP, false)).toBe("redo");
  expect(matchAction(ctrlY, DEFAULT_KEYMAP, true)).toBeNull();
  expect(matchAction(cmdY, DEFAULT_KEYMAP, true)).toBeNull();
});

test("plain keys are ignored while typing in a field, Mod combos are not", () => {
  const field = document.createElement("input");
  const area = document.createElement("textarea");
  const select = document.createElement("select");
  for (const target of [field, area, select]) {
    expect(press(" ", {}, false, target)).toBeNull();
    expect(press("ArrowLeft", {}, false, target)).toBeNull();
    expect(press(",", {}, false, target)).toBeNull();
    expect(press("s", { mod: true }, false, target)).toBe("save");
    expect(press(",", { mod: true }, false, target)).toBe("openSettings");
  }
  // A checkbox takes no text, so the plain keys stay with the transport.
  const box = document.createElement("input");
  box.type = "checkbox";
  expect(press(" ", {}, false, box)).toBe("playPause");
  expect(press("ArrowRight", {}, false, box)).toBe("nudgeForwardSmall");
});

test("a slider or a spin button keeps its plain keys; Space and Shift, Mod or Alt combos stay shortcuts", () => {
  const range = document.createElement("input");
  range.type = "range";
  const slider = document.createElement("div");
  slider.setAttribute("role", "slider");
  const spin = document.createElement("div");
  spin.setAttribute("role", "spinbutton");
  for (const target of [range, slider, spin]) {
    for (const key of ["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown"]) {
      expect(press(key, {}, false, target), key).toBeNull();
    }
    expect(press("Home", {}, false, target)).toBeNull();
    expect(press("ArrowLeft", { shift: true }, false, target)).toBe("nudgeBackMedium");
    expect(press("ArrowRight", { shift: true }, false, target)).toBe("nudgeForwardMedium");
    expect(press(" ", {}, false, target)).toBe("playPause");
    expect(press(",", {}, false, target)).toBe("toTrackStart");
    expect(press("ArrowLeft", { mod: true }, false, target)).toBe("nudgeBackLarge");
    expect(press("ArrowLeft", { alt: true }, false, target)).toBe("nudgeCuesBackSmall");
  }
  const seekBar = document.createElement("input");
  seekBar.type = "range";
  seekBar.dataset.transportKeys = "";
  expect(press("ArrowRight", {}, false, seekBar)).toBe("nudgeForwardSmall");
});

test("Home, End and the page keys are a slider's even when Settings binds them", () => {
  const range = document.createElement("input");
  range.type = "range";
  const keymap = { ...DEFAULT_KEYMAP, toTrackStart: ["Home"], nextCue: ["PageDown"] };
  const event = (key: string) => {
    const pressed = new KeyboardEvent("keydown", { key });
    Object.defineProperty(pressed, "target", { value: range });
    return pressed;
  };
  expect(matchAction(event("Home"), keymap, false)).toBeNull();
  expect(matchAction(event("PageDown"), keymap, false)).toBeNull();
  const away = new KeyboardEvent("keydown", { key: "Home" });
  Object.defineProperty(away, "target", { value: document.body });
  expect(matchAction(away, keymap, false)).toBe("toTrackStart");
});

test("a text field keeps its own undo and caret keys", () => {
  const field = document.createElement("input");
  expect(press("z", { mod: true }, false, field)).toBeNull();
  expect(press("Z", { mod: true, shift: true }, false, field)).toBeNull();
  expect(press("y", { mod: true }, false, field)).toBeNull();
  expect(press("ArrowLeft", { mod: true }, false, field)).toBeNull();
});

test("no two actions share a key combination", () => {
  const all = Object.values(DEFAULT_KEYMAP).flat();
  expect(new Set(all.map((binding) => binding.replace("Ctrl+", "Mod+"))).size).toBe(all.length);
  const unbound = Object.entries(DEFAULT_KEYMAP).filter(([, bindings]) => bindings.length === 0);
  expect(unbound.map(([action]) => action)).toEqual([
    "toggleShowMode",
    "toggleVideoWindow",
    "toggleNoteOverlay",
    "openLogFolder",
    "saveTemplate",
    "loadTemplate",
    "editAllTracks",
    "togglePerTrackVisibility",
    "resetToUsedTypes",
    "copyTypeVisibilityToAllTracks",
  ]);
});

function keydown(init: KeyboardEventInit, isMac: boolean, target: Element = document.body) {
  const event = new KeyboardEvent("keydown", { bubbles: true, ...init });
  Object.defineProperty(event, "target", { value: target });
  return matchAction(event, DEFAULT_KEYMAP, isMac);
}

test("Alt is part of a combination", () => {
  for (const isMac of [false, true]) {
    expect(keydown({ key: "ArrowLeft", code: "ArrowLeft", altKey: true }, isMac)).toBe(
      "nudgeCuesBackSmall",
    );
    expect(keydown({ key: "ArrowLeft", code: "ArrowLeft" }, isMac)).toBe("nudgeBackSmall");
  }
});

test("with Alt held the key is read from its position, not its character", () => {
  const held = { altKey: true, metaKey: true };
  expect(keydown({ key: "¬", code: "KeyL", ...held }, true)).toBe("toggleLabelOnCreate");
  expect(keydown({ key: "π", code: "KeyP", ...held }, true)).toBe("togglePauseWhileLabelling");
  expect(keydown({ key: "l", code: "KeyL", altKey: true, ctrlKey: true }, false)).toBe(
    "toggleLabelOnCreate",
  );
});

test("plain keys, Delete and Alt combinations type in a text field", () => {
  const field = document.createElement("input");
  for (const key of ["1", "s", "l", "Delete", "Backspace", "ArrowUp"]) {
    expect(keydown({ key, code: key }, false, field)).toBeNull();
  }
  expect(keydown({ key: "ArrowLeft", code: "ArrowLeft", altKey: true }, false, field)).toBeNull();
});

test("Mod+A and Mod+Alt+arrow belong to the text in a text field", () => {
  const field = document.createElement("input");
  expect(keydown({ key: "a", code: "KeyA", ctrlKey: true }, false, field)).toBeNull();
  const back = { key: "ArrowLeft", code: "ArrowLeft", ctrlKey: true, altKey: true };
  expect(keydown(back, false, field)).toBeNull();
  expect(keydown(back, false)).toBe("nudgeCuesBackLarge");
});

test("a held key does not drop a second cue", () => {
  expect(allowsRepeat("dropCue1")).toBe(false);
  expect(allowsRepeat("deleteCues")).toBe(false);
  expect(allowsRepeat("nudgeBackSmall")).toBe(true);
  expect(allowsRepeat("nudgeCuesForwardLarge")).toBe(true);
});

test("AltGr typing in a text field is not a shortcut", () => {
  const field = document.createElement("input");
  const altGrL = { key: "ł", code: "KeyL", ctrlKey: true, altKey: true };
  expect(keydown({ ...altGrL, modifierAltGraph: true } as KeyboardEventInit, false, field)).toBe(
    null,
  );
  expect(keydown({ ...altGrL, key: "l" }, false, field)).toBe("toggleLabelOnCreate");
});
