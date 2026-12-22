import { expect, test, vi } from "vitest";
import {
  assignKey,
  captureKey,
  checkAssign,
  DEFAULT_SLOT_KEYS,
  effectiveKeymap,
  keyLabel,
  SLOTS,
  slotKey,
} from "./bindings";
import { type Action, DEFAULT_KEYMAP, matchAction } from "./keymap";

interface Held {
  ctrl?: boolean;
  meta?: boolean;
  alt?: boolean;
  shift?: boolean;
  code?: string;
}

function keydown(key: string, held: Held = {}) {
  return new KeyboardEvent("keydown", {
    key,
    code: held.code ?? "",
    ctrlKey: held.ctrl ?? false,
    metaKey: held.meta ?? false,
    altKey: held.alt ?? false,
    shiftKey: held.shift ?? false,
  });
}

const press = (
  keymap: Record<Action, string[]>,
  key: string,
  held: Held = {},
  isMac = false,
  target: EventTarget = document.body,
) => {
  const event = keydown(key, held);
  Object.defineProperty(event, "target", { value: target });
  return matchAction(event, keymap, isMac);
};

/** The two modules as a page on `platform` loads them: the keys they hold are read at load. */
async function loadedOn(platform: string) {
  vi.resetModules();
  const named = vi.spyOn(navigator, "platform", "get").mockReturnValue(platform);
  try {
    return { ...(await import("./bindings")), ...(await import("./keymap")) };
  } finally {
    named.mockRestore();
  }
}

const SKIP_KEYS = [..."ABCDEFGHIJKLMNOPQRSTUVWXYZ", "Home", "End", "PageUp", "ArrowLeft"];

test("Windows and Linux have the same keys, fixed ones and the variants of a skip key too", async () => {
  const windows = await loadedOn("Win32");
  const linux = await loadedOn("Linux x86_64");
  expect(linux.effectiveKeymap({})).toEqual(windows.effectiveKeymap({}));
  expect(linux.DEFAULT_SLOT_KEYS).toEqual(windows.DEFAULT_SLOT_KEYS);
  for (const key of SKIP_KEYS) {
    const bindings = { skipBack: key };
    expect(linux.effectiveKeymap(bindings), key).toEqual(windows.effectiveKeymap(bindings));
    expect(linux.checkAssign({}, "skipBack", key), key).toEqual(
      windows.checkAssign({}, "skipBack", key),
    );
  }
});

test("a skip key's big cue move is Ctrl+Shift on Windows and Linux and Cmd+Option on macOS", async () => {
  for (const [platform, combo] of [
    ["Win32", "Mod+Shift+J"],
    ["Linux x86_64", "Mod+Shift+J"],
    ["MacIntel", "Mod+Alt+J"],
  ] as const) {
    const loaded = await loadedOn(platform);
    const map = loaded.effectiveKeymap({ skipBack: "J" });
    expect(map.nudgeCuesBackLarge, platform).toEqual([combo]);
    expect(loaded.effectiveKeymap({}).nudgeCuesBackLarge, platform).toEqual([
      combo.replace("J", "ArrowLeft"),
    ]);
    expect(loaded.effectiveKeymap({}).toggleLabelOnCreate, platform).toEqual([
      combo.replace("J", "L"),
    ]);
  }
});

test("a skip key whose Ctrl+Shift variant is a fixed key is refused off macOS only", async () => {
  // Ctrl+Shift+I imports cues; on macOS the variant is Cmd+Option+I, which is free.
  const windows = await loadedOn("Win32");
  expect(windows.checkAssign({}, "skipBack", "I")).toMatchObject({
    ok: false,
    reason: "fixed",
    combo: "Mod+Shift+I",
    action: "importCues",
  });
  expect(windows.effectiveKeymap({ skipBack: "I" }).nudgeBackSmall).toEqual(["ArrowLeft"]);
  const mac = await loadedOn("MacIntel");
  expect(mac.checkAssign({}, "skipBack", "I")).toMatchObject({ ok: true });
});

test.each([
  ["Win32", "L", "Mod+Shift+L", "toggleLabelOnCreate"],
  ["Win32", "P", "Mod+Shift+P", "togglePauseWhileLabelling"],
  ["MacIntel", "L", "Mod+Alt+L", "toggleLabelOnCreate"],
  ["MacIntel", "P", "Mod+Alt+P", "togglePauseWhileLabelling"],
])("on %s a skip key %s is refused, as %s is %s", async (platform, key, combo, action) => {
  const { checkAssign } = await loadedOn(platform);
  expect(checkAssign({}, "skipForward", key)).toMatchObject({
    ok: false,
    reason: "fixed",
    combo,
    action,
  });
});

test("with no bindings the keymap is the default one", () => {
  expect(effectiveKeymap({})).toEqual(DEFAULT_KEYMAP);
  expect(SLOTS).toHaveLength(30);
  expect(DEFAULT_SLOT_KEYS.dropCue10).toBe("0");
  expect(DEFAULT_SLOT_KEYS.skipBack).toBe("ArrowLeft");
});

test("Show Mode has no key until one is given, and a given key runs it", () => {
  expect(DEFAULT_SLOT_KEYS.toggleShowMode).toBeNull();
  expect(effectiveKeymap({}).toggleShowMode).toEqual([]);
  expect(effectiveKeymap({ toggleShowMode: "M" }).toggleShowMode).toEqual(["M"]);
});

test("Media Line-Up takes Ctrl or Cmd with a letter, Mod+L at first", () => {
  expect(DEFAULT_SLOT_KEYS.toggleLineUp).toBe("Mod+L");
  const keymap = effectiveKeymap({});
  expect(keymap.toggleLineUp).toEqual(["Mod+L"]);
  expect(press(keymap, "l", { ctrl: true })).toBe("toggleLineUp");
  expect(press(keymap, "l", { meta: true }, true)).toBe("toggleLineUp");
  expect(press(keymap, "l")).toBe("labelCue");
  // It is given a key with Ctrl or Cmd held, and only so.
  expect(captureKey(keydown("k", { ctrl: true }), "toggleLineUp")).toBe("Mod+K");
  expect(captureKey(keydown("k"), "toggleLineUp")).toBeNull();
  expect(captureKey(keydown("k", { ctrl: true, alt: true }), "toggleLineUp")).toBeNull();
  expect(captureKey(keydown("k", { ctrl: true }), "labelCue")).toBeNull();
  expect(checkAssign({}, "toggleLineUp", "Mod+K")).toEqual({ ok: true, takenFrom: [] });
  expect(checkAssign({}, "toggleLineUp", "K")).toEqual({ ok: false, reason: "invalid" });
  expect(checkAssign({}, "labelCue", "Mod+K")).toEqual({ ok: false, reason: "invalid" });
  expect(checkAssign({}, "toggleLineUp", "Mod+S")).toMatchObject({
    ok: false,
    reason: "fixed",
    action: "save",
  });
  // A move key's Ctrl or Cmd variant belongs to the move.
  expect(checkAssign({ skipBack: "J" }, "toggleLineUp", "Mod+J")).toMatchObject({
    ok: false,
    reason: "variant",
    other: "skipBack",
  });
  const moved = assignKey({}, "toggleLineUp", "Mod+K");
  expect(effectiveKeymap(moved).toggleLineUp).toEqual(["Mod+K"]);
  expect(slotKey({ toggleLineUp: "Ctrl+K" }, "toggleLineUp")).toBe("Mod+K");
  expect(slotKey({ toggleLineUp: "K" }, "toggleLineUp")).toBe("Mod+L");
  expect(keyLabel("Mod+L")).toBe("Mod+L");
});

test("Media Line-Up takes no Mod+Q, H, M or W, which the macOS menu keeps for itself", () => {
  for (const letter of ["Q", "H", "M", "W"]) {
    // A settings file that has one falls back to Mod+L.
    expect(slotKey({ toggleLineUp: `Mod+${letter}` }, "toggleLineUp")).toBe("Mod+L");
    expect(slotKey({ toggleLineUp: `Ctrl+${letter}` }, "toggleLineUp")).toBe("Mod+L");
    expect(checkAssign({}, "toggleLineUp", `Mod+${letter}`)).toEqual({
      ok: false,
      reason: "invalid",
    });
    expect(captureKey(keydown(letter.toLowerCase(), { ctrl: true }), "toggleLineUp")).toBeNull();
  }
  expect(slotKey({ toggleLineUp: "Mod+K" }, "toggleLineUp")).toBe("Mod+K");
  expect(captureKey(keydown("k", { ctrl: true }), "toggleLineUp")).toBe("Mod+K");
});

test("every slot's default key is the one the default keymap holds", () => {
  for (const slot of SLOTS) expect(slotKey({}, slot)).toBe(DEFAULT_SLOT_KEYS[slot]);
});

test("a rebound skip key carries its Shift, Mod, Alt and Mod+Shift variants", () => {
  const map = effectiveKeymap({ skipBack: "J", skipForward: "K" });
  expect(map.nudgeBackSmall).toEqual(["J"]);
  expect(map.nudgeBackMedium).toEqual(["Shift+J"]);
  expect(map.nudgeBackLarge).toEqual(["Mod+J"]);
  expect(map.nudgeCuesBackSmall).toEqual(["Alt+J"]);
  expect(map.nudgeCuesBackMedium).toEqual(["Alt+Shift+J"]);
  expect(map.nudgeCuesBackLarge).toEqual(["Mod+Shift+J"]);
  expect(map.nudgeForwardMedium).toEqual(["Shift+K"]);
  expect(map.nudgeCuesForwardLarge).toEqual(["Mod+Shift+K"]);
  // Nothing else changes.
  expect(map.save).toEqual(DEFAULT_KEYMAP.save);
  expect(map.undo).toEqual(DEFAULT_KEYMAP.undo);
});

test("a rebound key works at once, and the old key no longer does", () => {
  const map = effectiveKeymap({ skipBack: "J", labelCue: "M" });
  expect(press(map, "j")).toBe("nudgeBackSmall");
  expect(press(map, "J", { shift: true })).toBe("nudgeBackMedium");
  expect(press(map, "j", { ctrl: true })).toBe("nudgeBackLarge");
  expect(press(map, "ArrowLeft")).toBeNull();
  expect(press(map, "m")).toBe("labelCue");
  expect(press(map, "l")).toBeNull();
});

test("assigning a key another slot holds takes it away from that slot", () => {
  const next = assignKey({}, "labelCue", "S");
  expect(next).toEqual({ labelCue: "S", snapCuesToPlayhead: null });
  const map = effectiveKeymap(next);
  expect(map.labelCue).toEqual(["S"]);
  expect(map.snapCuesToPlayhead).toEqual([]);
  expect(press(map, "s")).toBe("labelCue");
});

test("assigning a slot's own default key stores nothing", () => {
  expect(assignKey({ labelCue: "M" }, "labelCue", "L")).toEqual({});
  expect(assignKey({}, "labelCue", "L")).toEqual({});
});

test("a key a slot gave up can be taken by the one that lost its own", () => {
  const first = assignKey({}, "labelCue", "S");
  const second = assignKey(first, "snapCuesToPlayhead", "L");
  expect(effectiveKeymap(second).snapCuesToPlayhead).toEqual(["L"]);
  expect(effectiveKeymap(second).labelCue).toEqual(["S"]);
});

test("removing a key leaves the slot unbound, and the action still works from the interface", () => {
  const next = assignKey({}, "fadeCue", null);
  expect(next).toEqual({ fadeCue: null });
  expect(effectiveKeymap(next).fadeCue).toEqual([]);
  expect(slotKey(next, "fadeCue")).toBeNull();
  expect(press(effectiveKeymap(next), "f")).toBeNull();
  // The action is still there for the interface to run; only its key is gone.
  expect(Object.keys(effectiveKeymap(next))).toContain("fadeCue");
  const none = assignKey({}, "skipBack", null);
  expect(effectiveKeymap(none).nudgeBackSmall).toEqual([]);
  expect(effectiveKeymap(none).nudgeCuesBackLarge).toEqual([]);
});

test("keys with Ctrl, Cmd or Alt, and Escape, Enter, Tab are not captured", () => {
  expect(captureKey(keydown("j", { ctrl: true }))).toBeNull();
  expect(captureKey(keydown("j", { meta: true }))).toBeNull();
  expect(captureKey(keydown("j", { alt: true }))).toBeNull();
  expect(captureKey(keydown("Escape"))).toBeNull();
  expect(captureKey(keydown("Enter"))).toBeNull();
  expect(captureKey(keydown("Tab"))).toBeNull();
  for (const lone of ["Shift", "Control", "Alt", "Meta", "CapsLock", "Dead", "AltGraph"]) {
    expect(captureKey(keydown(lone))).toBeNull();
  }
  expect(captureKey(keydown("j"))).toBe("J");
  expect(captureKey(keydown("J", { shift: true }))).toBe("Shift+J");
  expect(captureKey(keydown("ArrowUp"))).toBe("ArrowUp");
  expect(captureKey(keydown(" "))).toBe("Space");
  expect(captureKey(keydown(","))).toBe(",");
  expect(captureKey(keydown("ư"))).toBe("Ư");
  expect(captureKey(keydown("7"))).toBe("7");
});

test("Delete and Backspace mean remove", () => {
  expect(captureKey(keydown("Delete"))).toBe("remove");
  expect(captureKey(keydown("Backspace"))).toBe("remove");
});

test("a skip slot refuses punctuation, and Shift", () => {
  expect(assignKey({}, "skipBack", ";")).toEqual({});
  expect(assignKey({}, "skipForward", ",")).toEqual({});
  expect(assignKey({}, "skipBack", "Shift+J")).toEqual({});
  expect(checkAssign({}, "skipBack", ";")).toMatchObject({ ok: false, reason: "invalid" });
  // Other slots take punctuation.
  expect(assignKey({}, "labelCue", ";")).toEqual({ labelCue: ";" });
});

test("a skip slot takes a letter or a named key", () => {
  expect(assignKey({}, "skipBack", "J")).toEqual({ skipBack: "J" });
  expect(assignKey({}, "skipBack", "Ư")).toEqual({ skipBack: "Ư" });
  expect(assignKey({}, "skipForward", "Home")).toEqual({ skipForward: "Home" });
});

test("a skip slot refuses a digit, which Shift does not change on the keymap", () => {
  for (const digit of ["7", "0"]) {
    expect(checkAssign({}, "skipBack", digit)).toMatchObject({ ok: false, reason: "invalid" });
    expect(assignKey({}, "skipForward", digit)).toEqual({});
  }
  // A digit from the settings file is ignored too, and the stock key stays.
  expect(effectiveKeymap({ skipBack: "7" })).toEqual(DEFAULT_KEYMAP);
  // Other slots still take digits: that is what the drop keys are.
  expect(assignKey({}, "labelCue", "7")).toMatchObject({ labelCue: "7", dropCue7: null });
});

test("a binding the settings file made up is ignored", () => {
  const map = effectiveKeymap({
    notASlot: "Q",
    labelCue: "Mod+S",
    fadeCue: "x".repeat(40),
    playPause: "Alt+P",
    nextCue: "Escape",
    previousCue: "",
    toTrackStart: 5 as unknown as string,
  });
  expect(map).toEqual(DEFAULT_KEYMAP);
});

test("keys written in lower case in the file are read as the key they name", () => {
  expect(effectiveKeymap({ labelCue: "m" }).labelCue).toEqual(["M"]);
});

test("a skip key that would make a fixed shortcut is refused: S, Z and the rest", () => {
  // Mod+S saves, Mod+Z undoes.
  const s = checkAssign({}, "skipBack", "S");
  expect(s).toMatchObject({ ok: false, reason: "fixed", combo: "Mod+S", action: "save" });
  expect(assignKey({}, "skipBack", "S")).toEqual({});
  const z = checkAssign({}, "skipForward", "Z");
  expect(z).toMatchObject({ ok: false, reason: "fixed", combo: "Mod+Z", action: "undo" });
  for (const [key, action] of [
    ["A", "selectAllCues"],
    ["N", "newTrack"],
    ["O", "openProject"],
    ["E", "editTrack"],
    ["G", "goToCue"],
    ["T", "toggleBreakdown"],
    ["Y", "redo"],
  ] as const) {
    expect(checkAssign({}, "skipBack", key)).toMatchObject({ ok: false, reason: "fixed", action });
  }
  // Mod+Shift+L and Mod+Shift+P are the two label settings.
  expect(checkAssign({}, "skipBack", "L")).toMatchObject({ ok: false, reason: "fixed" });
  expect(checkAssign({}, "skipBack", "P")).toMatchObject({ ok: false, reason: "fixed" });
  // Home, End and J are free.
  expect(checkAssign({}, "skipBack", "J")).toMatchObject({ ok: true });
});

test("a skip key from the settings file that would make a fixed shortcut is ignored", () => {
  const map = effectiveKeymap({ skipBack: "S" });
  expect(map.nudgeBackSmall).toEqual(["ArrowLeft"]);
  expect(map.save).toEqual(["Mod+S"]);
});

test("copy, cut and paste belong to the page: Mod+C, X and V are refused too", () => {
  for (const key of ["C", "X", "V"]) {
    expect(checkAssign({}, "skipBack", key)).toMatchObject({ ok: false, reason: "fixed" });
  }
});

test("a variant of a skip key that another slot holds is refused, both ways", () => {
  const withSkip = assignKey({}, "skipBack", "J");
  // labelCue = Shift+J would be the medium step.
  expect(checkAssign(withSkip, "labelCue", "Shift+J")).toMatchObject({
    ok: false,
    reason: "variant",
    combo: "Shift+J",
    other: "skipBack",
  });
  expect(assignKey(withSkip, "labelCue", "Shift+J")).toBe(withSkip);
  // And the other way round: labelCue holds Shift+J, then skipBack = J is refused.
  const withLabel = assignKey({}, "labelCue", "Shift+J");
  expect(withLabel).toEqual({ labelCue: "Shift+J" });
  expect(checkAssign(withLabel, "skipBack", "J")).toMatchObject({
    ok: false,
    reason: "variant",
    combo: "Shift+J",
    other: "labelCue",
  });
  expect(assignKey(withLabel, "skipBack", "J")).toBe(withLabel);
});

test("two skip slots on the same key: the later assignment takes it, the other slot is unbound", () => {
  const first = assignKey({}, "skipBack", "J");
  const second = assignKey(first, "skipForward", "J");
  expect(second).toEqual({ skipBack: null, skipForward: "J" });
  expect(effectiveKeymap(second).nudgeBackSmall).toEqual([]);
  expect(effectiveKeymap(second).nudgeForwardMedium).toEqual(["Shift+J"]);
});

test("the settings file with two slots on one key gives one of them the key, the earlier slot", () => {
  const map = effectiveKeymap({ labelCue: "M", fadeCue: "M" });
  // labelCue comes before fadeCue in the list of slots.
  expect(map.labelCue).toEqual(["M"]);
  expect(map.fadeCue).toEqual([]);
  expect(press(map, "m")).toBe("labelCue");
});

test("a key written in the file beats another slot's stock key", () => {
  const map = effectiveKeymap({ labelCue: "S" });
  expect(map.labelCue).toEqual(["S"]);
  expect(map.snapCuesToPlayhead).toEqual([]);
});

test("a binding in the file that makes a variant of another bound slot loses the key", () => {
  const map = effectiveKeymap({ skipBack: "J", fadeCue: "Shift+J" });
  expect(map.nudgeBackMedium).toEqual(["Shift+J"]);
  expect(map.fadeCue).toEqual([]);
});

test("the answer is the same however the file orders its slots", () => {
  const a = effectiveKeymap({ labelCue: "M", fadeCue: "M", skipBack: "J" });
  const b = effectiveKeymap({ skipBack: "J", fadeCue: "M", labelCue: "M" });
  expect(a).toEqual(b);
});

test("typing a rebound key in a text field does not run it", () => {
  const map = effectiveKeymap({ labelCue: "J", skipBack: "H" });
  const input = document.createElement("input");
  document.body.append(input);
  expect(press(map, "j", {}, false, input)).toBeNull();
  expect(press(map, "J", { shift: true }, false, input)).toBeNull();
  expect(press(map, "h", { alt: true, code: "KeyH" }, false, input)).toBeNull();
  // The same keys outside a field run.
  expect(press(map, "j")).toBe("labelCue");
  input.remove();
});

test("a Mod variant of a rebound skip key is left to the text in a field", () => {
  const map = effectiveKeymap({ skipBack: "H" });
  const input = document.createElement("input");
  document.body.append(input);
  expect(press(map, "h", { ctrl: true }, false, input)).toBeNull();
  expect(press(map, "h", { ctrl: true })).toBe("nudgeBackLarge");
  input.remove();
});

test("on a Mac the Option variant of a rebound key still matches when Option changes the character", async () => {
  const mac = await loadedOn("MacIntel");
  const map = mac.effectiveKeymap({ skipBack: "J", skipForward: "K" });
  // Option+J types the delta sign; the key's place says it is J.
  const event = keydown("∆", { alt: true, code: "KeyJ" });
  expect(matchAction(event, map, true)).toBe("nudgeCuesBackSmall");
  const cmd = keydown("∆", { alt: true, meta: true, code: "KeyJ" });
  expect(matchAction(cmd, map, true)).toBe("nudgeCuesBackLarge");
  const shifted = keydown("Ï", { alt: true, shift: true, code: "KeyJ" });
  expect(matchAction(shifted, map, true)).toBe("nudgeCuesBackMedium");
  // A named key is read through Option as well.
  const named = mac.effectiveKeymap({ skipForward: "Home" });
  expect(matchAction(keydown("Home", { alt: true, code: "Home" }), named, true)).toBe(
    "nudgeCuesForwardSmall",
  );
});

test("the key a slot holds, as a person reads it", () => {
  expect(keyLabel("ArrowLeft")).toBe("←");
  expect(keyLabel("ArrowRight")).toBe("→");
  expect(keyLabel("ArrowUp")).toBe("↑");
  expect(keyLabel("ArrowDown")).toBe("↓");
  expect(keyLabel("Shift+J")).toBe("Shift+J");
  expect(keyLabel("Space")).toBe("Space");
  expect(keyLabel("J")).toBe("J");
});

test("a key pressed on a non-Latin layout is kept as the Latin letter where it sits", () => {
  expect(captureKey(keydown("д", { code: "KeyL" }))).toBe("L");
  expect(captureKey(keydown("Д", { code: "KeyL", shift: true }))).toBe("Shift+L");
  expect(captureKey(keydown("л", { code: "KeyK", ctrl: true }), "toggleLineUp")).toBe("Mod+K");
  expect(captureKey(keydown("a", { code: "KeyQ" }))).toBe("A");
  expect(captureKey(keydown("б", { code: "Comma" }))).toBe(",");
  expect(captureKey(keydown("Б", { code: "Comma", shift: true }))).toBe("<");
});

test("Find cues takes Ctrl or Cmd with a letter, Mod+F at first", () => {
  expect(DEFAULT_SLOT_KEYS.findCue).toBe("Mod+F");
  expect(press(effectiveKeymap({}), "f", { ctrl: true })).toBe("findCue");
  expect(effectiveKeymap(assignKey({}, "findCue", "Mod+K")).findCue).toEqual(["Mod+K"]);
  expect(checkAssign({}, "findCue", "K")).toEqual({ ok: false, reason: "invalid" });
});
