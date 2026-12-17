import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { expect, test } from "vitest";
import { MemoryBackend } from "../backend/memory";
import { DEFAULT_SETTINGS } from "../backend/port";
import { useDocument } from "../document/store";
import { useSettings } from "../settings/store";
import { openApp, sampleProject } from "../test/app";
import { useUi } from "./ui";

async function open(settings = DEFAULT_SETTINGS) {
  const backend = new MemoryBackend();
  await backend.saveSettings(structuredClone(settings));
  const app = await openApp(sampleProject(["/music/song.wav"]), backend);
  await app.user.keyboard("{Control>},{/Control}");
  const dialog = within(await screen.findByRole("dialog", { name: "Settings" }));
  await app.user.click(dialog.getByRole("tab", { name: "Shortcuts" }));
  return { app, dialog, backend };
}

const saved = (backend: MemoryBackend) => backend.loadSettings().then((s) => s.shortcuts);
const bindings = () => useSettings.getState().settings.shortcuts.bindings;
const slotButton = (dialog: ReturnType<typeof within>, name: string | RegExp) =>
  dialog.getByRole("button", { name });
const withShortcuts = (patch: Partial<typeof DEFAULT_SETTINGS.shortcuts>) => ({
  ...DEFAULT_SETTINGS,
  shortcuts: { ...structuredClone(DEFAULT_SETTINGS.shortcuts), ...patch },
});

test("the Shortcuts section lists every slot with its key", async () => {
  const { dialog } = await open();
  const expected: [string, string][] = [
    ["Play / Pause", "Space"],
    ["Move the playhead back", "←"],
    ["Move the playhead forward", "→"],
    ["Go to the previous cue", "↑"],
    ["Go to the next cue", "↓"],
    ["Go to start", ","],
    ["Previous track", "<"],
    ["Next track", ">"],
    ["Return to start on stop", "R"],
    ["Bring the selected cues to the playhead", "S"],
    ["Label the cue", "L"],
    ["Set the fade of the cue", "F"],
    ["Drop a cue of type 1", "1"],
    ["Drop a cue of type 9", "9"],
    ["Drop a cue of type 10", "0"],
  ];
  for (const [name, key] of expected) {
    expect(slotButton(dialog, `${name}: ${key}`)).toBeTruthy();
  }
  expect(dialog.getAllByRole("listitem")).toHaveLength(29);
});

test("Media Line-Up shows Ctrl+L and takes another key pressed with Ctrl", async () => {
  const { app, dialog } = await open();
  await app.user.click(slotButton(dialog, "Media Line-Up: Ctrl+L"));
  // A plain key is not one for this slot: the wait goes on.
  await app.user.keyboard("k");
  expect(slotButton(dialog, "Media Line-Up: Press a key…")).toBeTruthy();
  await app.user.keyboard("{Control>}k{/Control}");
  expect(slotButton(dialog, "Media Line-Up: Ctrl+K")).toBeTruthy();
  expect(bindings()).toEqual({ toggleLineUp: "Mod+K" });
});

test("Media Line-Up does not take Ctrl+Q: the wait goes on, and Ctrl+K is taken", async () => {
  const { app, dialog } = await open();
  await app.user.click(slotButton(dialog, "Media Line-Up: Ctrl+L"));
  await app.user.keyboard("{Control>}q{/Control}");
  expect(slotButton(dialog, "Media Line-Up: Press a key…")).toBeTruthy();
  expect(bindings()).toEqual({});
  await app.user.keyboard("{Control>}k{/Control}");
  expect(slotButton(dialog, "Media Line-Up: Ctrl+K")).toBeTruthy();
  expect(bindings()).toEqual({ toggleLineUp: "Mod+K" });
});

test("clicking a slot and pressing a key rebinds it at once", async () => {
  const { app, dialog, backend } = await open();
  await app.user.click(slotButton(dialog, "Label the cue: L"));
  expect(slotButton(dialog, "Label the cue: Press a key…").textContent).toBe("Press a key…");
  await app.user.keyboard("m");
  expect(slotButton(dialog, "Label the cue: M")).toBeTruthy();
  expect(bindings()).toEqual({ labelCue: "M" });
  expect((await saved(backend)).bindings).toEqual({ labelCue: "M" });
  expect(screen.getByRole("dialog", { name: "Settings" })).toBeTruthy();
});

test("a key with Shift can be bound to a slot that takes one", async () => {
  const { app, dialog } = await open();
  await app.user.click(slotButton(dialog, "Label the cue: L"));
  await app.user.keyboard("{Shift>}j{/Shift}");
  expect(bindings()).toEqual({ labelCue: "Shift+J" });
});

test("pressing a key in use shows which slot lost it", async () => {
  const { app, dialog } = await open();
  await app.user.click(slotButton(dialog, "Label the cue: L"));
  await app.user.keyboard("s");
  expect(bindings()).toEqual({ labelCue: "S", snapCuesToPlayhead: null });
  expect(slotButton(dialog, "Bring the selected cues to the playhead: None")).toBeTruthy();
  const note = dialog.getByRole("status").textContent ?? "";
  expect(note).toContain("Label the cue is now S.");
  expect(note).toContain("Bring the selected cues to the playhead has no key now.");
});

test("a key that would make a fixed shortcut is refused and says which", async () => {
  const { app, dialog } = await open();
  await app.user.click(slotButton(dialog, "Move the playhead back: ←"));
  await app.user.keyboard("s");
  const refused = dialog.getByRole("alert").textContent ?? "";
  expect(refused).toContain("Ctrl+S");
  expect(refused).toContain("Save");
  expect(bindings()).toEqual({});
  // The slot stops waiting, with its old key.
  expect(slotButton(dialog, "Move the playhead back: ←")).toBeTruthy();
  await app.user.click(slotButton(dialog, "Move the playhead forward: →"));
  await app.user.keyboard("z");
  expect(dialog.getByRole("alert").textContent).toContain("Undo");
  expect(bindings()).toEqual({});
});

test("a variant another slot holds is refused and says which slot", async () => {
  const { app, dialog } = await open();
  await app.user.click(slotButton(dialog, "Move the playhead back: ←"));
  await app.user.keyboard("j");
  expect(bindings()).toEqual({ skipBack: "J" });
  await app.user.click(slotButton(dialog, "Label the cue: L"));
  await app.user.keyboard("{Shift>}j{/Shift}");
  const refused = dialog.getByRole("alert").textContent ?? "";
  expect(refused).toContain("Shift+J");
  expect(refused).toContain("Move the playhead back");
  expect(bindings()).toEqual({ skipBack: "J" });
});

test("a move slot refuses punctuation and says so", async () => {
  const { app, dialog } = await open();
  await app.user.click(slotButton(dialog, "Move the playhead back: ←"));
  await app.user.keyboard(";");
  expect(dialog.getByRole("alert").textContent).toContain("a letter or a named key");
  expect(bindings()).toEqual({});
});

test("while a slot waits for a key, the key does not run its action", async () => {
  const { app, dialog } = await open();
  const state = () => app.services.transport.getState().status;
  await app.user.click(slotButton(dialog, "Go to the next cue: ↓"));
  await app.user.keyboard("{ }");
  expect(state()).not.toBe("playing");
  // Space is taken from play and bound here.
  expect(bindings()).toEqual({ nextCue: "Space", playPause: null });
  expect(state()).not.toBe("playing");

  await app.user.click(slotButton(dialog, "Label the cue: L"));
  await app.user.keyboard("1");
  expect(useDocument.getState().document.cues).toHaveLength(0);
  expect(bindings().labelCue).toBe("1");
});

test("Escape while a slot waits only stops the wait; the dialog stays", async () => {
  const { app, dialog } = await open();
  await app.user.click(slotButton(dialog, "Label the cue: L"));
  await app.user.keyboard("{Escape}");
  expect(screen.getByRole("dialog", { name: "Settings" })).toBeTruthy();
  expect(slotButton(dialog, "Label the cue: L")).toBeTruthy();
  expect(bindings()).toEqual({});
  // A second Escape, with nothing waiting, closes the dialog as it always did.
  await app.user.keyboard("{Escape}");
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(useUi.getState().settingsOpen).toBe(false);
});

test("clicking outside the slot stops the wait without binding anything", async () => {
  const { app, dialog } = await open();
  await app.user.click(slotButton(dialog, "Label the cue: L"));
  await app.user.click(dialog.getByText("Step sizes"));
  expect(slotButton(dialog, "Label the cue: L")).toBeTruthy();
  await app.user.keyboard("q");
  expect(bindings()).toEqual({});
});

test("Delete or Backspace while waiting removes the key", async () => {
  const { app, dialog } = await open();
  await app.user.click(slotButton(dialog, "Set the fade of the cue: F"));
  await app.user.keyboard("{Delete}");
  expect(slotButton(dialog, "Set the fade of the cue: None")).toBeTruthy();
  expect(bindings()).toEqual({ fadeCue: null });
  await app.user.click(slotButton(dialog, "Label the cue: L"));
  await app.user.keyboard("{Backspace}");
  expect(bindings()).toEqual({ fadeCue: null, labelCue: null });
});

test("a slot can be freed with its Remove button", async () => {
  const { app, dialog } = await open();
  await app.user.click(dialog.getByRole("button", { name: "Remove the key of Next track" }));
  expect(bindings()).toEqual({ nextTrack: null });
  expect(slotButton(dialog, "Next track: None")).toBeTruthy();
});

test("a key combination with Ctrl is not taken as a key and the wait goes on", async () => {
  const { app, dialog } = await open();
  await app.user.click(slotButton(dialog, "Label the cue: L"));
  await app.user.keyboard("{Control>}m{/Control}");
  expect(bindings()).toEqual({});
  expect(slotButton(dialog, "Label the cue: Press a key…")).toBeTruthy();
  await app.user.keyboard("m");
  expect(bindings()).toEqual({ labelCue: "M" });
});

test("the three step sizes take an amount from 1 to 600 and a unit", async () => {
  const { app, dialog, backend } = await open();
  const small = dialog.getByLabelText("Small step") as HTMLInputElement;
  const unit = dialog.getByLabelText("Unit of the small step") as HTMLSelectElement;
  expect([small.value, unit.value]).toEqual(["1", "frames"]);
  expect((dialog.getByLabelText("Large step (with Ctrl or Cmd)") as HTMLInputElement).value).toBe(
    "5",
  );
  for (const bad of ["0", "601", "2.5", "abc", "-1", ""]) {
    await app.user.clear(small);
    if (bad !== "") await app.user.paste(bad);
    expect(small.getAttribute("aria-invalid")).toBe("true");
    await app.user.tab();
    expect(small.value).toBe("1");
    expect((await saved(backend)).nudge.small.amount).toBe(1);
  }
  await app.user.tripleClick(small);
  await app.user.paste("12");
  expect((await saved(backend)).nudge.small.amount).toBe(1);
  await app.user.keyboard("{Enter}");
  expect((await saved(backend)).nudge.small).toEqual({ amount: 12, unit: "frames" });
  await app.user.selectOptions(unit, "seconds");
  expect((await saved(backend)).nudge.small).toEqual({ amount: 12, unit: "seconds" });
  await app.user.tripleClick(small);
  await app.user.paste("600");
  await app.user.tab();
  const nudge = (await saved(backend)).nudge;
  expect(nudge.small.amount).toBe(600);
  expect(Number.isInteger(nudge.small.amount)).toBe(true);
  expect(nudge.medium).toEqual({ amount: 10, unit: "frames" });
});

test("a step size that is refused does not stop the unit from changing", async () => {
  const { app, dialog } = await open();
  const medium = dialog.getByLabelText("Medium step (with Shift)") as HTMLInputElement;
  await app.user.tripleClick(medium);
  await app.user.paste("abc");
  await app.user.selectOptions(dialog.getByLabelText("Unit of the medium step"), "seconds");
  expect(useSettings.getState().settings.shortcuts.nudge.medium).toEqual({
    amount: 10,
    unit: "seconds",
  });
});

test("Restore Defaults puts back the keys and the step sizes in one save", async () => {
  const custom = withShortcuts({
    bindings: { labelCue: "M", fadeCue: null },
    nudge: {
      small: { amount: 2, unit: "seconds" },
      medium: { amount: 20, unit: "frames" },
      large: { amount: 9, unit: "frames" },
    },
  });
  const { app, dialog, backend } = await open(custom);
  expect(bindings()).toEqual({ labelCue: "M", fadeCue: null });
  expect((dialog.getByLabelText("Small step") as HTMLInputElement).value).toBe("2");
  let writes = 0;
  const real = backend.saveSettings.bind(backend);
  backend.saveSettings = async (settings) => {
    writes += 1;
    return real(settings);
  };
  await app.user.click(dialog.getByRole("button", { name: "Restore Defaults" }));
  await waitFor(() => expect(bindings()).toEqual({}));
  const now = await saved(backend);
  expect(now).toEqual(DEFAULT_SETTINGS.shortcuts);
  expect(writes).toBe(1);
  expect((dialog.getByLabelText("Small step") as HTMLInputElement).value).toBe("1");
  expect((dialog.getByLabelText("Unit of the small step") as HTMLSelectElement).value).toBe(
    "frames",
  );
  expect(slotButton(dialog, "Label the cue: L")).toBeTruthy();
});

test("Restore Defaults leaves the other sections alone", async () => {
  const { app, dialog, backend } = await open();
  await app.user.click(dialog.getByRole("tab", { name: "Backup" }));
  await app.user.click(dialog.getByRole("checkbox", { name: "Back up automatically" }));
  await app.user.click(dialog.getByRole("tab", { name: "Shortcuts" }));
  await app.user.click(slotButton(dialog, "Label the cue: L"));
  await app.user.keyboard("m");
  await app.user.click(dialog.getByRole("button", { name: "Restore Defaults" }));
  await waitFor(() => expect(bindings()).toEqual({}));
  expect((await backend.loadSettings()).backup.enabled).toBe(false);
});

test("a binding the settings file made up does not break the section", async () => {
  const messy = withShortcuts({
    bindings: { notASlot: "Q", labelCue: "Mod+S", fadeCue: "x".repeat(40) },
  });
  const { dialog } = await open(messy);
  expect(slotButton(dialog, "Label the cue: L")).toBeTruthy();
  expect(slotButton(dialog, "Set the fade of the cue: F")).toBeTruthy();
  expect(dialog.getAllByRole("listitem")).toHaveLength(29);
});

test("a rebound key shows on the slot when the file gave it", async () => {
  const { dialog } = await open(withShortcuts({ bindings: { labelCue: "m", dropCue3: null } }));
  expect(slotButton(dialog, "Label the cue: M")).toBeTruthy();
  expect(slotButton(dialog, "Drop a cue of type 3: None")).toBeTruthy();
  act(() => undefined);
});

test("a press anywhere outside the waiting slot ends the wait, so a key typed there is not taken", async () => {
  const { app, dialog } = await open();
  await app.user.click(slotButton(dialog, "Label the cue: L"));
  const small = dialog.getByLabelText("Small step");
  // Some engines do not move focus on a click, so no blur ends the wait: the press itself must.
  fireEvent.pointerDown(small);
  expect(slotButton(dialog, "Label the cue: L")).toBeTruthy();
  const notPrevented = fireEvent.keyDown(small, { key: "5" });
  expect(notPrevented).toBe(true);
  expect(bindings()).toEqual({});
});

test("a press on the waiting slot itself keeps it waiting", async () => {
  const { app, dialog } = await open();
  await app.user.click(slotButton(dialog, "Label the cue: L"));
  fireEvent.pointerDown(slotButton(dialog, "Label the cue: Press a key…"));
  await app.user.keyboard("m");
  expect(bindings()).toEqual({ labelCue: "M" });
});

test("the release of the key that was taken is not a press of the button", async () => {
  const { app, dialog } = await open();
  const button = slotButton(dialog, "Go to the next cue: ↓");
  await app.user.click(button);
  fireEvent.keyDown(button, { key: " ", code: "Space" });
  expect(bindings()).toEqual({ nextCue: "Space", playPause: null });
  // The release comes after the wait has ended: it must still not reach the button.
  const notPrevented = fireEvent.keyUp(button, { key: " ", code: "Space" });
  expect(notPrevented).toBe(false);
  expect(slotButton(dialog, "Go to the next cue: Space")).toBeTruthy();
  // Any other release is left alone.
  expect(fireEvent.keyUp(button, { key: "a", code: "KeyA" })).toBe(true);
});
