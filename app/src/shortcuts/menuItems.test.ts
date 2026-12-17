import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { expect, test } from "vitest";
import en from "../i18n/en.json";
import { MENU_ACTIONS } from "./useShortcuts";

const MENU_RS = readFileSync(resolve(process.cwd(), "src-tauri/src/menu.rs"), "utf8");

// The shell's menu is written in English only: its words follow the page's.
const LABELS: Record<string, string> = {
  editAllTracks: en.tracks.editAll,
  togglePerTrackVisibility: en.cueTypes.perTrack,
  resetToUsedTypes: en.cueTypes.resetToUsed,
  copyTypeVisibilityToAllTracks: en.cueTypes.copyToAll,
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
