import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { expect, test } from "vitest";
import en from "../i18n/en.json";
import { SLOTS } from "./bindings";
import { DEFAULT_KEYMAP } from "./keymap";
import { MENU_ACTIONS, menuAccelerator, menuKeys } from "./useShortcuts";

const MENU_RS = readFileSync(resolve(process.cwd(), "src-tauri/src/menu.rs"), "utf8");

// The shell's menu is written in English only: its words follow the page's.
const LABELS: Record<string, string> = {
  importCues: en.import.menu,
  exportCues: en.export.menu,
  saveTemplate: en.templates.save,
  loadTemplate: en.templates.load,
  editAllTracks: en.tracks.editAll,
  togglePerTrackVisibility: en.cueTypes.perTrack,
  resetToUsedTypes: en.cueTypes.resetToUsed,
  copyTypeVisibilityToAllTracks: en.cueTypes.copyToAll,
  toggleNoteOverlay: en.tools.noteOverlay,
  toggleLineUp: en.lineUp.label,
  openLogFolder: en.tools.openLogFolder,
  toggleVideoWindow: en.window.video,
};

test("the shell sends the page exactly the menu items the page carries out", () => {
  const list = MENU_RS.match(/const PAGE_ITEMS: &\[&str\] = &\[([^\]]*)\]/)?.[1] ?? "";
  const items = [...list.matchAll(/"(\w+)"/g)].map((match) => match[1]);
  expect(items.sort()).toEqual(Object.keys(MENU_ACTIONS).sort());
  expect(Object.keys(LABELS).sort()).toEqual(items.sort());
  // Quit is given by a constant, so every id written out is one the page must carry out.
  const ids = [...MENU_RS.matchAll(/with_id\(\s*app,\s*"(\w+)"/g)].map((match) => match[1]);
  expect(ids.sort()).toEqual(items.sort());
});

test("each menu item of the shell reads as the page's own words", () => {
  for (const [id, label] of Object.entries(LABELS)) {
    const item = new RegExp(`with_id\\(\\s*app,\\s*"${id}",\\s*"([^"]+)"`).exec(MENU_RS);
    expect(item?.[1], id).toBe(label);
  }
});

test("a menu item shows its action's key, unless Settings can change that key", () => {
  const reassignable = new Set<string>(SLOTS);
  for (const [id, action] of Object.entries(MENU_ACTIONS)) {
    const item = new RegExp(
      `with_id\\(\\s*app,\\s*"${id}",\\s*"[^"]+",\\s*true,\\s*(?:false,\\s*)?(Some\\("([^"]+)"\\)|None::<&str>),?\\s*\\)`,
    ).exec(MENU_RS);
    expect(item, id).not.toBeNull();
    const keys = reassignable.has(action) ? [] : DEFAULT_KEYMAP[action];
    expect(item?.[2], id).toBe(keys[0]?.replace("Mod+", "CmdOrCtrl+"));
  }
  expect(reassignable.has("toggleLineUp")).toBe(true);
});

test("the items with a tick are the shell's check items and the ones the page ticks", () => {
  const list = MENU_RS.match(/const CHECK_ITEMS: &\[&str\] = &\[([^\]]*)\]/)?.[1] ?? "";
  const ticked = [...list.matchAll(/"(\w+)"/g)].map((match) => match[1]);
  const built = [...MENU_RS.matchAll(/CheckMenuItem::with_id\(\s*app,\s*"(\w+)"/g)].map(
    (match) => match[1],
  );
  expect(ticked.sort()).toEqual(["toggleLineUp", "toggleNoteOverlay"]);
  expect(built.sort()).toEqual(ticked);
});

test("a keymap combination becomes the shell's menu key, or none", () => {
  expect(menuAccelerator("Mod+L")).toBe("CmdOrCtrl+L");
  expect(menuAccelerator("Mod+Shift+I")).toBe("CmdOrCtrl+Shift+I");
  expect(menuAccelerator("Mod+Alt+P")).toBe("CmdOrCtrl+Alt+P");
  expect(menuAccelerator("Shift+V")).toBe("Shift+V");
  expect(menuAccelerator("7")).toBe("7");
  expect(menuAccelerator("F12")).toBe("F12");
  expect(menuAccelerator("ArrowLeft")).toBe("ArrowLeft");
  for (const none of [undefined, "", ",", "<", "Mod+<", "Space", "Ctrl+Y", "F13", "Escape", "é"]) {
    expect(menuAccelerator(none), String(none)).toBeNull();
  }
});

test("every menu key the stock keymap gives is one the shell's menu shows", () => {
  const keys = Object.fromEntries(
    menuKeys(DEFAULT_KEYMAP).map((item) => [item.id, item.accelerator]),
  );
  expect(keys).toMatchObject({
    importCues: "CmdOrCtrl+Shift+I",
    exportCues: "CmdOrCtrl+Shift+E",
    toggleLineUp: "CmdOrCtrl+L",
    toggleVideoWindow: null,
    editAllTracks: null,
  });
  expect(Object.keys(keys).sort()).toEqual(Object.keys(MENU_ACTIONS).sort());
});
