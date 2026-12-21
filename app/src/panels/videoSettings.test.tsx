import { act, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { MemoryBackend } from "../backend/memory";
import { DEFAULT_SETTINGS } from "../backend/port";
import en from "../i18n/en.json";
import vi_ from "../i18n/vi.json";
import { useSettings } from "../settings/store";
import { resetShowMode, setShowMode } from "../show/showMode";
import { openApp, sampleProject } from "../test/app";
import { useLineUp } from "../timeline/lineUp";
import { useUi } from "./ui";

class FakeResizeObserver {
  observe() {}
  unobserve() {}
  disconnect() {}
}

beforeEach(() => {
  vi.stubGlobal("ResizeObserver", FakeResizeObserver);
  resetShowMode();
});

const video = () => useSettings.getState().settings.video;

async function openVideoSettings(backend = new MemoryBackend()) {
  const app = await openApp(sampleProject(["/m/a.wav"]), backend);
  act(() => useUi.setState({ settingsOpen: true }));
  const dialog = within(await screen.findByRole("dialog", { name: "Settings" }));
  await app.user.click(dialog.getByRole("tab", { name: "Video" }));
  return { ...app, dialog };
}

test("Settings › Video sets every part of the Notes Overlay and of the video window", async () => {
  const { user, dialog } = await openVideoSettings();
  await user.click(dialog.getByRole("checkbox", { name: "Show the Notes Overlay" }));
  expect(video().notesOverlay.enabled).toBe(true);
  await user.click(dialog.getByRole("checkbox", { name: "Shrink the text to fit" }));
  expect(video().notesOverlay.fit).toBe(false);
  await user.selectOptions(dialog.getByRole("combobox", { name: "Position" }), "top");
  expect(video().notesOverlay.align).toBe("top");
  await user.selectOptions(dialog.getByRole("combobox", { name: "Text colour" }), "white");
  expect(video().notesOverlay.color).toBe("white");
  await user.click(dialog.getByRole("checkbox", { name: "Show the cue ID before the note" }));
  expect(video().notesOverlay.showCueId).toBe(false);
  await user.click(dialog.getByRole("checkbox", { name: "Show the timecode" }));
  expect(video().windowOverlay.timecode).toBe(false);
  await user.click(dialog.getByRole("checkbox", { name: "Show the countdown" }));
  expect(video().windowOverlay.countdown).toBe(false);
});

test("the corner logo is on at first, and turning it off is saved", async () => {
  const backend = new MemoryBackend();
  const { user, dialog } = await openVideoSettings(backend);
  const logo = dialog.getByRole("checkbox", { name: "Show the Cuebo logo in the corner" });
  expect((logo as HTMLInputElement).checked).toBe(true);
  await user.click(logo);
  expect(video().windowOverlay.logo).toBe(false);
  await waitFor(async () =>
    expect((await backend.loadSettings()).video.windowOverlay.logo).toBe(false),
  );
  await user.click(logo);
  await waitFor(async () =>
    expect((await backend.loadSettings()).video.windowOverlay.logo).toBe(true),
  );
});

test("a font size outside 12 to 200 is held at the nearest end", async () => {
  const { user, dialog } = await openVideoSettings();
  const size = dialog.getByRole("textbox", { name: "Text size (px)" });
  await user.clear(size);
  await user.type(size, "500{Enter}");
  expect(video().notesOverlay.fontSize).toBe(200);
  expect((size as HTMLInputElement).value).toBe("200");
  await user.clear(size);
  await user.type(size, "3{Enter}");
  expect(video().notesOverlay.fontSize).toBe(12);
});

test("the background takes a colour and its opacity", async () => {
  const { user, dialog } = await openVideoSettings();
  const colour = dialog.getByLabelText("Background colour") as HTMLInputElement;
  expect(colour.value).toBe("#000000");
  act(() => {
    colour.value = "#123456";
    colour.dispatchEvent(new Event("change", { bubbles: true }));
  });
  await waitFor(() => expect(video().notesOverlay.background).toBe("#123456B3"));
  const opacity = dialog.getByRole("textbox", { name: "Background opacity (%)" });
  await user.clear(opacity);
  await user.type(opacity, "100{Enter}");
  expect(video().notesOverlay.background).toBe("#123456FF");
});

test("Restore Defaults puts the section back", async () => {
  const backend = new MemoryBackend();
  await backend.saveSettings({
    ...structuredClone(DEFAULT_SETTINGS),
    video: {
      ...structuredClone(DEFAULT_SETTINGS.video),
      notesOverlay: { ...DEFAULT_SETTINGS.video.notesOverlay, enabled: true, fontSize: 90 },
    },
  });
  const { user, dialog } = await openVideoSettings(backend);
  await user.click(dialog.getByRole("button", { name: "Restore Defaults" }));
  expect(video()).toEqual(DEFAULT_SETTINGS.video);
});

test("Show Mode locks the fields of the section", async () => {
  const { user } = await openVideoSettings();
  // Turning Show Mode on closes the dialogs; open Settings again in it.
  await act(() => setShowMode(true));
  act(() => useUi.setState({ settingsOpen: true }));
  const dialog = within(await screen.findByRole("dialog", { name: "Settings" }));
  await user.click(dialog.getByRole("tab", { name: "Video" }));
  const fields = [
    ...dialog.getAllByRole("checkbox"),
    ...dialog.getAllByRole("combobox"),
    ...dialog.getAllByRole("textbox"),
    dialog.getByLabelText("Background colour"),
    dialog.getByRole("button", { name: "Restore Defaults" }),
  ];
  expect(fields.length).toBeGreaterThan(8);
  for (const field of fields) {
    expect((field as HTMLInputElement).disabled, field.outerHTML).toBe(true);
  }
});

test("Tools › Enable Note Overlay turns the overlay on and off, and says which", async () => {
  const app = await openApp(sampleProject(["/m/a.wav"]));
  const open = () => app.user.click(screen.getByRole("button", { name: "Tools" }));
  await open();
  const item = () => screen.getByRole("menuitemcheckbox", { name: "Enable Note Overlay" });
  expect(item().getAttribute("aria-checked")).toBe("false");
  await app.user.click(item());
  expect(video().notesOverlay.enabled).toBe(true);
  await open();
  expect(item().getAttribute("aria-checked")).toBe("true");
  await app.user.click(item());
  expect(video().notesOverlay.enabled).toBe(false);
});

test("Tools › Enable Note Overlay still works in Show Mode", async () => {
  const app = await openApp(sampleProject(["/m/a.wav"]));
  await act(() => setShowMode(true));
  await app.user.click(screen.getByRole("button", { name: "Tools" }));
  await app.user.click(screen.getByRole("menuitemcheckbox", { name: "Enable Note Overlay" }));
  expect(video().notesOverlay.enabled).toBe(true);
});

test("Tools › Media Line-Up shows the lanes and says so; Show Mode leaves it on, and Ctrl+L too", async () => {
  const app = await openApp(sampleProject(["/m/a.wav"]));
  useLineUp.setState({ on: false });
  const open = () => app.user.click(screen.getByRole("button", { name: "Tools" }));
  const item = () => screen.getByRole("menuitemcheckbox", { name: "Media Line-Up" });
  await open();
  expect(item().getAttribute("aria-checked")).toBe("false");
  await app.user.click(item());
  expect(useLineUp.getState().on).toBe(true);
  await act(() => setShowMode(true));
  await open();
  expect(item().getAttribute("aria-checked")).toBe("true");
  await app.user.click(item());
  expect(useLineUp.getState().on).toBe(false);
  await app.user.keyboard("{Control>}l{/Control}");
  expect(useLineUp.getState().on).toBe(true);
  act(() => {
    useLineUp.setState({ on: false });
    resetShowMode();
  });
});

test("Tools in the macOS menu turns the overlay and Line-Up on and off, also in Show Mode", async () => {
  const backend = new MemoryBackend();
  await openApp(sampleProject(["/m/a.wav"]), backend);
  useLineUp.setState({ on: false });
  await act(() => setShowMode(true));
  await act(async () => backend.chooseMenuItem("toggleNoteOverlay"));
  act(() => backend.chooseMenuItem("toggleLineUp"));
  expect(video().notesOverlay.enabled).toBe(true);
  expect(useLineUp.getState().on).toBe(true);
  act(() => useUi.setState({ settingsOpen: true }));
  await screen.findByRole("dialog", { name: "Settings" });
  await act(async () => backend.chooseMenuItem("toggleNoteOverlay"));
  act(() => backend.chooseMenuItem("toggleLineUp"));
  expect(video().notesOverlay.enabled).toBe(true);
  expect(useLineUp.getState().on).toBe(true);
  act(() => {
    useUi.setState({ settingsOpen: false });
    useLineUp.setState({ on: false });
    resetShowMode();
  });
});

test("the ticks of the macOS menu follow the overlay and Line-Up, however they change", async () => {
  const backend = new MemoryBackend();
  await backend.saveSettings({
    ...DEFAULT_SETTINGS,
    video: {
      ...DEFAULT_SETTINGS.video,
      notesOverlay: { ...DEFAULT_SETTINGS.video.notesOverlay, enabled: true },
    },
  });
  const app = await openApp(sampleProject(["/m/a.wav"]), backend);
  act(() => useLineUp.setState({ on: false }));
  const ticks = () =>
    Object.fromEntries((backend.menuChecks.at(-1) ?? []).map((item) => [item.id, item.checked]));
  // The settings read at the start tick the overlay.
  await waitFor(() => expect(ticks()).toEqual({ toggleNoteOverlay: true, toggleLineUp: false }));
  await app.user.keyboard("{Control>}l{/Control}");
  expect(ticks()).toEqual({ toggleNoteOverlay: true, toggleLineUp: true });
  await app.user.click(screen.getByRole("button", { name: "Tools" }));
  await app.user.click(screen.getByRole("menuitemcheckbox", { name: "Enable Note Overlay" }));
  expect(ticks()).toEqual({ toggleNoteOverlay: false, toggleLineUp: true });
  await act(() => setShowMode(true));
  await act(async () => backend.chooseMenuItem("toggleNoteOverlay"));
  expect(ticks()).toEqual({ toggleNoteOverlay: true, toggleLineUp: true });
  // A dialog refuses the item: the page sends nothing, so the shell's own tick, put back
  // after the click, stays as it was.
  const sent = backend.menuChecks.length;
  act(() => useUi.setState({ settingsOpen: true }));
  await screen.findByRole("dialog", { name: "Settings" });
  await act(async () => backend.chooseMenuItem("toggleNoteOverlay"));
  act(() => backend.chooseMenuItem("toggleLineUp"));
  expect(backend.menuChecks.length).toBe(sent);
  act(() => {
    useUi.setState({ settingsOpen: false });
    useLineUp.setState({ on: false });
    resetShowMode();
  });
});

test("every new text exists in English and in Vietnamese", () => {
  const keys = [
    ["settings", "video"],
    ["video", "notesOverlay"],
    ["video", "enabled"],
    ["video", "fontSize"],
    ["video", "fit"],
    ["video", "align"],
    ["video", "aligns", "top"],
    ["video", "aligns", "middle"],
    ["video", "aligns", "bottom"],
    ["video", "color"],
    ["video", "colors", "cueType"],
    ["video", "colors", "black"],
    ["video", "colors", "white"],
    ["video", "showCueId"],
    ["video", "background"],
    ["video", "opacity"],
    ["video", "window"],
    ["video", "windowTimecode"],
    ["video", "windowCountdown"],
    ["video", "windowHint"],
    ["tools", "menu"],
    ["tools", "noteOverlay"],
  ];
  const read = (tree: unknown, path: string[]) =>
    path.reduce<unknown>((node, key) => (node as Record<string, unknown> | undefined)?.[key], tree);
  for (const path of keys) {
    expect(typeof read(en, path), path.join(".")).toBe("string");
    expect(typeof read(vi_, path), path.join(".")).toBe("string");
  }
});
