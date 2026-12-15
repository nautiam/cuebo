import { expect, test } from "vitest";
import { type Action, DEFAULT_KEYMAP, matchAction } from "./keymap";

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
  ["e", { mod: true }, "editTrack"],
  [",", { mod: true }, "openSettings"],
  ["z", { mod: true }, "undo"],
  ["Z", { mod: true, shift: true }, "redo"],
])("%s %o → %s", (key, held, action) => {
  expect(press(key, held, false)).toBe(action);
  expect(press(key, held, true)).toBe(action);
});

test("keys with no binding, or with Alt held, match nothing", () => {
  expect(press("q")).toBeNull();
  expect(press("s")).toBeNull();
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
  // A slider or a checkbox takes no text, so the plain keys stay with the transport.
  const slider = document.createElement("input");
  slider.type = "range";
  expect(press(" ", {}, false, slider)).toBe("playPause");
  expect(press("ArrowRight", {}, false, slider)).toBe("nudgeForwardSmall");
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
  expect(Object.values(DEFAULT_KEYMAP).every((bindings) => bindings.length > 0)).toBe(true);
});
