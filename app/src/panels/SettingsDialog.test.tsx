import { act, screen, within } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { MemoryBackend } from "../backend/memory";
import { DEFAULT_SETTINGS, type Settings } from "../backend/port";
import { useDocument } from "../document/store";
import { useSettings } from "../settings/store";
import { openApp, sampleProject, startApp } from "../test/app";

type App = Awaited<ReturnType<typeof startApp>>;

async function openSettings(app: App, title = "Settings", tab = "Tracks") {
  await app.user.keyboard("{Control>},{/Control}");
  const dialog = await screen.findByRole("dialog", { name: title });
  await app.user.click(within(dialog).getByRole("tab", { name: tab }));
  return within(dialog);
}

const checkbox = (dialog: ReturnType<typeof within>, name: string) =>
  dialog.getByRole("checkbox", { name }) as HTMLInputElement;
const saved = (backend: MemoryBackend) => backend.loadSettings();

test("changing the language re-renders every visible string at once", async () => {
  const app = await openApp(sampleProject(["/music/song.wav"]));
  const dialog = await openSettings(app);
  await app.user.click(dialog.getByRole("tab", { name: "Language" }));
  await app.user.click(dialog.getByRole("radio", { name: "Tiếng Việt" }));

  const inVietnamese = within(screen.getByRole("dialog", { name: "Cài đặt" }));
  expect(inVietnamese.getByRole("tab", { name: "Ngôn ngữ" })).toBeTruthy();
  expect(screen.getByRole("button", { name: "Track mới", hidden: true })).toBeTruthy();
  expect(screen.getByRole("button", { name: "Phát", hidden: true })).toBeTruthy();
  expect(screen.getByText("Bản dựng này chưa có lõi phát âm thanh")).toBeTruthy();
  expect(useSettings.getState().settings.language).toBe("vi");

  // jsdom reports an English system.
  await app.user.click(inVietnamese.getByRole("radio", { name: "Theo hệ điều hành" }));
  expect(screen.getByRole("dialog", { name: "Settings" })).toBeTruthy();
  expect(screen.getByRole("button", { name: "New Track", hidden: true })).toBeTruthy();
  expect(useSettings.getState().settings.language).toBeNull();
});

test("a change is saved immediately, with no Save button", async () => {
  const backend = new MemoryBackend();
  const app = await startApp(backend);
  const dialog = await openSettings(app);
  await app.user.selectOptions(dialog.getByLabelText("Default frame rate"), "25");
  expect((await backend.loadSettings()).trackDefaults.frameRate).toBe("25");
  const preRoll = dialog.getByLabelText("Default pre-roll (seconds)");
  await app.user.clear(preRoll);
  await app.user.type(preRoll, "2.5");
  expect((await backend.loadSettings()).trackDefaults.preRollSeconds).toBe(2.5);
  expect(dialog.queryByRole("button", { name: /save/i })).toBeNull();

  await app.user.click(dialog.getByRole("button", { name: "Done" }));
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("Restore Defaults resets only its own section", async () => {
  const backend = new MemoryBackend();
  const custom: Settings = {
    ...DEFAULT_SETTINGS,
    language: "en",
    recentProjects: ["/shows/a.cuebo"],
    trackDefaults: { frameRate: "24", preRollSeconds: 8 },
    returnToStartOnStop: true,
  };
  await backend.saveSettings(custom);
  const app = await startApp(backend);
  const dialog = await openSettings(app);
  expect((dialog.getByLabelText("Default frame rate") as HTMLSelectElement).value).toBe("24");
  expect((dialog.getByLabelText("Default pre-roll (seconds)") as HTMLInputElement).value).toBe("8");

  await app.user.click(dialog.getByRole("button", { name: "Restore Defaults" }));
  expect(await backend.loadSettings()).toEqual({
    ...custom,
    trackDefaults: DEFAULT_SETTINGS.trackDefaults,
  });
  expect((dialog.getByLabelText("Default frame rate") as HTMLSelectElement).value).toBe("30");
  expect((dialog.getByLabelText("Default pre-roll (seconds)") as HTMLInputElement).value).toBe("0");

  await app.user.selectOptions(dialog.getByLabelText("Default frame rate"), "29.97");
  await app.user.click(dialog.getByRole("tab", { name: "Language" }));
  expect((dialog.getByRole("radio", { name: "English" }) as HTMLInputElement).checked).toBe(true);
  await app.user.click(dialog.getByRole("button", { name: "Restore Defaults" }));
  expect(await backend.loadSettings()).toEqual({
    ...custom,
    language: null,
    trackDefaults: { frameRate: "29.97", preRollSeconds: 0 },
  });
  expect(
    (dialog.getByRole("radio", { name: "Same as the system" }) as HTMLInputElement).checked,
  ).toBe(true);
});

test("new tracks use the defaults chosen here", async () => {
  const backend = new MemoryBackend();
  const app = await openApp(sampleProject([]), backend);
  const dialog = await openSettings(app);
  await app.user.selectOptions(dialog.getByLabelText("Default frame rate"), "25");
  const preRoll = dialog.getByLabelText("Default pre-roll (seconds)");
  await app.user.clear(preRoll);
  await app.user.type(preRoll, "2");
  await app.user.keyboard("{Escape}");
  expect(screen.queryByRole("dialog")).toBeNull();

  act(() => backend.dropFiles(["/music/a.wav"]));
  await app.user.click(await screen.findByRole("button", { name: "No LTC" }));
  expect(useDocument.getState().document.tracks[0]).toMatchObject({
    frameRate: "25",
    preRollSeconds: 2,
  });
  await app.user.click(screen.getByRole("button", { name: "New Track" }));
  const track = within(await screen.findByRole("dialog", { name: "New Track" }));
  expect((track.getByLabelText("Frame rate") as HTMLSelectElement).value).toBe("25");
  expect((track.getByLabelText("Pre-roll (seconds)") as HTMLInputElement).value).toBe("2");
});

test("settings that fail to load fall back to the defaults and say so", async () => {
  class BrokenBackend extends MemoryBackend {
    override loadSettings(): Promise<Settings> {
      return Promise.reject({ code: "io", message: "disk" });
    }
  }
  const app = await startApp(new BrokenBackend());
  const dialog = await openSettings(app);
  expect(
    dialog.getByText("Your settings could not be read. The defaults are in use."),
  ).toBeTruthy();
  expect((dialog.getByLabelText("Default frame rate") as HTMLSelectElement).value).toBe("30");
});

test("settings that fail to save say so", async () => {
  class ReadOnlyBackend extends MemoryBackend {
    override saveSettings(): Promise<void> {
      return Promise.reject({ code: "io", message: "read-only" });
    }
  }
  const app = await startApp(new ReadOnlyBackend());
  const dialog = await openSettings(app);
  expect(dialog.queryByText("Your settings could not be saved.")).toBeNull();
  await app.user.selectOptions(dialog.getByLabelText("Default frame rate"), "25");
  expect(await dialog.findByText("Your settings could not be saved.")).toBeTruthy();
  // The choice still holds for this session.
  expect(useSettings.getState().settings.trackDefaults.frameRate).toBe("25");
});

test("a pre-roll default outside 0 to 3600 is refused", async () => {
  const backend = new MemoryBackend();
  const app = await startApp(backend);
  const dialog = await openSettings(app);
  const preRoll = dialog.getByLabelText("Default pre-roll (seconds)");
  const saved = async () => (await backend.loadSettings()).trackDefaults.preRollSeconds;

  await app.user.clear(preRoll);
  expect(dialog.getByText("Pre-roll must be between 0 and 3600 seconds.")).toBeTruthy();
  await app.user.type(preRoll, "3600");
  expect(await saved()).toBe(3600);
  expect(dialog.queryByText("Pre-roll must be between 0 and 3600 seconds.")).toBeNull();
  await app.user.type(preRoll, "1");
  expect(dialog.getByText("Pre-roll must be between 0 and 3600 seconds.")).toBeTruthy();
  expect(await saved()).toBe(3600);
  await app.user.clear(preRoll);
  await app.user.type(preRoll, "-5");
  expect(await saved()).toBe(3600);
  await app.user.clear(preRoll);
  await app.user.type(preRoll, "abc");
  expect(await saved()).toBe(3600);

  // A refused value is not kept: the dialog reopens on what is saved.
  await app.user.keyboard("{Escape}");
  const again = await openSettings(app);
  expect((again.getByLabelText("Default pre-roll (seconds)") as HTMLInputElement).value).toBe(
    "3600",
  );
});

test("the Cues section comes first and shows every option with its saved value", async () => {
  const backend = new MemoryBackend();
  await backend.saveSettings({
    ...DEFAULT_SETTINGS,
    returnToStartOnStop: true,
    cues: {
      ...DEFAULT_SETTINGS.cues,
      labelOnCreate: true,
      pauseWhileLabelling: true,
      defaultFadeSeconds: 1.5,
      countdown: false,
      autoScroll: false,
      playheadFollowsDrag: false,
      rowHeight: "large",
      columns: [
        { id: "note", shown: true },
        { id: "number", shown: false },
        { id: "fade", shown: true },
      ],
    },
  });
  const app = await startApp(backend);
  await app.user.keyboard("{Control>},{/Control}");
  const dialog = within(await screen.findByRole("dialog", { name: "Settings" }));
  const tabs = dialog.getAllByRole("tab").map((tab) => tab.textContent);
  expect(tabs).toEqual([
    "Cues",
    "Tracks",
    "Shortcuts",
    "Backup",
    "Audio Output",
    "Timecode",
    "OSC",
    "Video",
    "Language",
  ]);
  expect(dialog.getByRole("tab", { name: "Cues" }).getAttribute("aria-selected")).toBe("true");
  expect(checkbox(dialog, "Label cues when they are created").checked).toBe(true);
  expect((dialog.getByRole("radio", { name: "Pause" }) as HTMLInputElement).checked).toBe(true);
  expect((dialog.getByLabelText("Default fade (seconds)") as HTMLInputElement).value).toBe("1.5");
  expect(checkbox(dialog, "Countdown to the next and from the previous cue").checked).toBe(false);
  expect(checkbox(dialog, "Return to start on stop").checked).toBe(true);
  expect(checkbox(dialog, "Auto-scroll the cue list").checked).toBe(false);
  expect(checkbox(dialog, "Move the playhead with a dragged cue").checked).toBe(false);
  expect((dialog.getByLabelText("Row height") as HTMLSelectElement).value).toBe("large");
  const columns = within(dialog.getByRole("list", { name: "Columns" }))
    .getAllByRole("checkbox")
    .map((box) => [box.getAttribute("aria-label"), (box as HTMLInputElement).checked]);
  expect(columns).toEqual([
    ["NOTE", true],
    ["CUE", false],
    ["FADE", true],
  ]);
});

test("each option applies at once and is saved", async () => {
  const backend = new MemoryBackend();
  const app = await startApp(backend);
  const dialog = await openSettings(app, "Settings", "Cues");
  await app.user.click(checkbox(dialog, "Label cues when they are created"));
  await app.user.click(dialog.getByRole("radio", { name: "Pause" }));
  await app.user.click(checkbox(dialog, "Countdown to the next and from the previous cue"));
  await app.user.click(checkbox(dialog, "Return to start on stop"));
  await app.user.click(checkbox(dialog, "Auto-scroll the cue list"));
  await app.user.click(checkbox(dialog, "Move the playhead with a dragged cue"));
  await app.user.selectOptions(dialog.getByLabelText("Row height"), "small");
  const { cues, returnToStartOnStop } = await saved(backend);
  expect(returnToStartOnStop).toBe(true);
  expect(cues).toMatchObject({
    labelOnCreate: true,
    pauseWhileLabelling: true,
    countdown: false,
    autoScroll: false,
    playheadFollowsDrag: false,
    rowHeight: "small",
  });
  expect(useSettings.getState().settings.cues.rowHeight).toBe("small");
});

test("Enter in the default pre-roll keeps it and leaves Settings open", async () => {
  const backend = new MemoryBackend();
  const app = await startApp(backend);
  const dialog = await openSettings(app);
  const preRoll = dialog.getByLabelText("Default pre-roll (seconds)");
  await app.user.clear(preRoll);
  await app.user.type(preRoll, "4{Enter}");
  expect((await saved(backend)).trackDefaults.preRollSeconds).toBe(4);
  expect(screen.getByRole("dialog", { name: "Settings" })).toBeTruthy();
});

test("a refused default pre-roll goes back to the saved one on Enter or when the field is left", async () => {
  const backend = new MemoryBackend();
  const app = await startApp(backend);
  const dialog = await openSettings(app);
  const preRoll = dialog.getByLabelText("Default pre-roll (seconds)") as HTMLInputElement;
  await app.user.clear(preRoll);
  await app.user.type(preRoll, "4");
  await app.user.clear(preRoll);
  await app.user.type(preRoll, "abc{Enter}");
  expect(preRoll.value).toBe("4");
  expect(preRoll.getAttribute("aria-invalid")).toBe("false");
  await app.user.clear(preRoll);
  await app.user.type(preRoll, "-5");
  await app.user.tab();
  expect(preRoll.value).toBe("4");
  expect((await saved(backend)).trackDefaults.preRollSeconds).toBe(4);
});

test("the default fade accepts 0 to 3600 or empty when the field is left", async () => {
  const backend = new MemoryBackend();
  const app = await startApp(backend);
  const dialog = await openSettings(app, "Settings", "Cues");
  const fade = dialog.getByLabelText("Default fade (seconds)") as HTMLInputElement;
  await app.user.type(fade, "1,5");
  await app.user.tab();
  expect((await saved(backend)).cues.defaultFadeSeconds).toBe(1.5);
  await app.user.tripleClick(fade);
  await app.user.paste("0");
  await app.user.keyboard("{Enter}");
  expect((await saved(backend)).cues.defaultFadeSeconds).toBe(0);
  // Enter saves the field; it does not press Close.
  expect(screen.getByRole("dialog", { name: "Settings" })).toBeTruthy();
  await app.user.clear(fade);
  await app.user.tab();
  expect((await saved(backend)).cues.defaultFadeSeconds).toBeNull();
});

test("a refused default fade shows the error while typing and goes back when the field is left", async () => {
  const backend = new MemoryBackend();
  const app = await startApp(backend);
  const dialog = await openSettings(app, "Settings", "Cues");
  const fade = dialog.getByLabelText("Default fade (seconds)") as HTMLInputElement;
  await app.user.type(fade, "2");
  await app.user.tab();
  for (const bad of ["abc", "3601"]) {
    await app.user.tripleClick(fade);
    await app.user.paste(bad);
    expect(fade.getAttribute("aria-invalid")).toBe("true");
    await app.user.tab();
    expect(fade.value).toBe("2");
    expect(fade.getAttribute("aria-invalid")).toBe("false");
    expect(useSettings.getState().settings.cues.defaultFadeSeconds).toBe(2);
  }
});

test("typing a fade key by key saves nothing until the field is left", async () => {
  const backend = new MemoryBackend();
  const app = await startApp(backend);
  const dialog = await openSettings(app, "Settings", "Cues");
  const before = useSettings.getState().settings.cues.defaultFadeSeconds;
  const fade = dialog.getByLabelText("Default fade (seconds)") as HTMLInputElement;
  for (const text of ["9", "99", "999", "9999"]) {
    await app.user.clear(fade);
    await app.user.type(fade, text);
    expect(useSettings.getState().settings.cues.defaultFadeSeconds).toBe(before);
  }
  await app.user.tab();
  expect(useSettings.getState().settings.cues.defaultFadeSeconds).toBe(before);
  expect(fade.value).toBe(before === null ? "" : String(before));
});

test("columns can be ticked and reordered; Reset Order and Reset Widths each leave the other alone", async () => {
  const backend = new MemoryBackend();
  await backend.saveSettings({
    ...DEFAULT_SETTINGS,
    cues: { ...DEFAULT_SETTINGS.cues, columnWidths: { note: 120 } },
  });
  const app = await startApp(backend);
  const dialog = await openSettings(app, "Settings", "Cues");
  const list = within(dialog.getByRole("list", { name: "Columns" }));
  await app.user.click(list.getByRole("checkbox", { name: "FADE" }));
  await app.user.click(list.getByRole("button", { name: "Move NOTE up" }));
  expect((await saved(backend)).cues.columns).toEqual([
    { id: "number", shown: true },
    { id: "note", shown: true },
    { id: "fade", shown: false },
    { id: "trigger", shown: false },
    { id: "osc", shown: false },
    { id: "command", shown: false },
  ]);
  await app.user.click(dialog.getByRole("button", { name: "Reset Order" }));
  let cues = (await saved(backend)).cues;
  expect(cues.columns).toEqual([
    { id: "number", shown: true },
    { id: "fade", shown: false },
    { id: "note", shown: true },
    { id: "trigger", shown: false },
    { id: "osc", shown: false },
    { id: "command", shown: false },
  ]);
  expect(cues.columnWidths).toEqual({ note: 120 });
  await app.user.click(dialog.getByRole("button", { name: "Reset Widths" }));
  cues = (await saved(backend)).cues;
  expect(cues.columnWidths).toEqual({});
  expect(cues.columns[1]).toEqual({ id: "fade", shown: false });
});

test("Restore Defaults in Cues leaves Tracks, Backup and Shortcuts alone", async () => {
  const backend = new MemoryBackend();
  const custom: Settings = {
    ...DEFAULT_SETTINGS,
    returnToStartOnStop: true,
    trackDefaults: { frameRate: "24", preRollSeconds: 3 },
    tracks: { numbering: "nameOnly", skipToStartOnChange: false, endOfTrack: "advance" },
    backup: { ...DEFAULT_SETTINGS.backup, keep: 3 },
    shortcuts: { ...DEFAULT_SETTINGS.shortcuts, bindings: { save: "Mod+K" } },
    cues: { ...DEFAULT_SETTINGS.cues, countdown: false, columnWidths: { note: 90 } },
  };
  await backend.saveSettings(custom);
  const app = await startApp(backend);
  const dialog = await openSettings(app, "Settings", "Cues");
  await app.user.click(dialog.getByRole("button", { name: "Restore Defaults" }));
  expect(await saved(backend)).toEqual({
    ...custom,
    returnToStartOnStop: false,
    cues: DEFAULT_SETTINGS.cues,
  });
  expect(checkbox(dialog, "Countdown to the next and from the previous cue").checked).toBe(true);
});

test("Restore Defaults in Tracks also resets numbering and go-to-start", async () => {
  const backend = new MemoryBackend();
  const custom: Settings = {
    ...DEFAULT_SETTINGS,
    trackDefaults: { frameRate: "24", preRollSeconds: 3 },
    tracks: { numbering: "nameOnly", skipToStartOnChange: false, endOfTrack: "playNext" },
    cues: { ...DEFAULT_SETTINGS.cues, countdown: false },
  };
  await backend.saveSettings(custom);
  const app = await startApp(backend);
  const dialog = await openSettings(app);
  expect((dialog.getByLabelText("Track numbering") as HTMLSelectElement).value).toBe("nameOnly");
  expect(checkbox(dialog, "Go to the start when changing tracks").checked).toBe(false);
  await app.user.selectOptions(dialog.getByLabelText("Track numbering"), "numberOnly");
  expect((await saved(backend)).tracks.numbering).toBe("numberOnly");
  await app.user.click(dialog.getByRole("button", { name: "Restore Defaults" }));
  expect(await saved(backend)).toEqual({
    ...custom,
    trackDefaults: DEFAULT_SETTINGS.trackDefaults,
    tracks: DEFAULT_SETTINGS.tracks,
  });
});

const folderNow = (backend: MemoryBackend) => backend.loadSettings().then((s) => s.backup.folder);

test("the Backup section shows the folder in use and can change or reset it", async () => {
  const backend = new MemoryBackend();
  const app = await openApp(sampleProject(["/music/song.wav"]), backend);
  const dialog = await openSettings(app, "Settings", "Backup");
  expect(await dialog.findByText("/memory/Backups")).toBeTruthy();
  backend.queuePick("/my/backups");
  await app.user.click(dialog.getByRole("button", { name: "Change Folder…" }));
  expect(await dialog.findByText("/my/backups")).toBeTruthy();
  expect(await folderNow(backend)).toBe("/my/backups");
  backend.queuePick(null);
  await app.user.click(dialog.getByRole("button", { name: "Change Folder…" }));
  expect(await folderNow(backend)).toBe("/my/backups");
  await app.user.click(dialog.getByRole("button", { name: "Use Default Folder" }));
  expect(await dialog.findByText("/memory/Backups")).toBeTruthy();
  expect(await folderNow(backend)).toBeNull();
});

test("turning auto backup off greys out the interval and the count", async () => {
  const backend = new MemoryBackend();
  const app = await openApp(sampleProject(["/music/song.wav"]), backend);
  const dialog = await openSettings(app, "Settings", "Backup");
  const every = dialog.getByLabelText("Back up every (minutes)") as HTMLInputElement;
  const keep = dialog.getByLabelText("Backups to keep for each project") as HTMLInputElement;
  expect([every.disabled, keep.disabled]).toEqual([false, false]);
  await app.user.click(checkbox(dialog, "Back up automatically"));
  expect([every.disabled, keep.disabled]).toEqual([true, true]);
  expect((await saved(backend)).backup.enabled).toBe(false);
  await app.user.click(checkbox(dialog, "Back up automatically"));
  expect([every.disabled, keep.disabled]).toEqual([false, false]);
  expect((await saved(backend)).backup.enabled).toBe(true);
});

test("the interval and the count take whole numbers in their range, saved when the field is left", async () => {
  const backend = new MemoryBackend();
  const app = await openApp(sampleProject(["/music/song.wav"]), backend);
  const dialog = await openSettings(app, "Settings", "Backup");
  const every = dialog.getByLabelText("Back up every (minutes)") as HTMLInputElement;
  const keep = dialog.getByLabelText("Backups to keep for each project") as HTMLInputElement;
  for (const bad of ["0", "121", "7.5", "abc", "1e1"]) {
    await app.user.tripleClick(every);
    await app.user.paste(bad);
    expect(every.getAttribute("aria-invalid")).toBe("true");
    await app.user.tab();
    expect(every.value).toBe("5");
    expect((await saved(backend)).backup.intervalMinutes).toBe(5);
  }
  await app.user.tripleClick(every);
  await app.user.paste("10");
  expect((await saved(backend)).backup.intervalMinutes).toBe(5);
  await app.user.keyboard("{Enter}");
  expect((await saved(backend)).backup.intervalMinutes).toBe(10);
  for (const bad of ["0", "201", "2.5"]) {
    await app.user.tripleClick(keep);
    await app.user.paste(bad);
    await app.user.tab();
    expect(keep.value).toBe("20");
  }
  await app.user.tripleClick(keep);
  await app.user.paste("200");
  await app.user.tab();
  expect(Number.isInteger((await saved(backend)).backup.keep)).toBe(true);
  expect((await saved(backend)).backup.keep).toBe(200);
});

test("Back Up Now says where the backup went, or why it failed", async () => {
  const backend = new MemoryBackend();
  const app = await openApp(sampleProject(["/music/song.wav"]), backend);
  const dialog = await openSettings(app, "Settings", "Backup");
  await app.user.click(dialog.getByRole("button", { name: "Back Up Now" }));
  const done = await dialog.findByRole("status");
  expect(done.textContent).toContain("/memory/Backups/a ");
  expect(backend.backups()).toHaveLength(1);

  vi.spyOn(backend, "backupProject").mockRejectedValue({ code: "io", message: "read-only" });
  await app.user.click(dialog.getByRole("button", { name: "Back Up Now" }));
  const failed = await dialog.findByRole("alert");
  expect(failed.textContent).toContain("The file could not be read or written.");
  expect(failed.textContent).toContain("read-only");
  expect(dialog.queryByRole("status")).toBeNull();
});

test("Back Up Now is off while no project is open", async () => {
  const app = await startApp();
  const dialog = await openSettings(app, "Settings", "Backup");
  expect((dialog.getByRole("button", { name: "Back Up Now" }) as HTMLButtonElement).disabled).toBe(
    true,
  );
});

test("a folder dialog that fails says so in the Backup section", async () => {
  const backend = new MemoryBackend();
  const app = await openApp(sampleProject(["/music/song.wav"]), backend);
  const dialog = await openSettings(app, "Settings", "Backup");
  vi.spyOn(backend, "pickFolder").mockRejectedValue({ code: "io", message: "no dialog" });
  await app.user.click(dialog.getByRole("button", { name: "Change Folder…" }));
  const alert = await dialog.findByRole("alert");
  expect(alert.textContent).toContain("The file could not be read or written.");
  expect(alert.textContent).toContain("no dialog");
  expect(await folderNow(backend)).toBeNull();
  // The next try, which works, clears it.
  vi.spyOn(backend, "pickFolder").mockResolvedValue("/my/backups");
  await app.user.click(dialog.getByRole("button", { name: "Change Folder…" }));
  expect(await dialog.findByText("/my/backups")).toBeTruthy();
  expect(dialog.queryByRole("alert")).toBeNull();
});

test("Mod+Shift+, opens the settings on Audio Output", async () => {
  const app = await openApp(sampleProject(["/music/song.wav"]));
  await app.user.keyboard("{Control>}{Shift>}<{/Shift}{/Control}");
  const dialog = within(await screen.findByRole("dialog", { name: "Settings" }));
  expect(dialog.getByRole("tab", { name: "Audio Output" }).getAttribute("aria-selected")).toBe(
    "true",
  );
  expect(dialog.getByText("No audio engine in this build")).toBeTruthy();
  // On the start screen too, like Mod+,.
  await app.user.click(dialog.getByRole("button", { name: "Done" }));
  app.view.unmount();
  const fresh = await startApp();
  await fresh.user.keyboard("{Control>}{Shift>}<{/Shift}{/Control}");
  const again = within(await screen.findByRole("dialog", { name: "Settings" }));
  expect(again.getByRole("tab", { name: "Audio Output" }).getAttribute("aria-selected")).toBe(
    "true",
  );
});

test("Mod+, still opens the settings on the first section", async () => {
  const app = await openApp(sampleProject(["/music/song.wav"]));
  await app.user.keyboard("{Control>}{Shift>}<{/Shift}{/Control}");
  const first = within(await screen.findByRole("dialog", { name: "Settings" }));
  await app.user.click(first.getByRole("button", { name: "Done" }));
  expect(screen.queryByRole("dialog")).toBeNull();
  await app.user.keyboard("{Control>},{/Control}");
  const dialog = within(await screen.findByRole("dialog", { name: "Settings" }));
  expect(dialog.getByRole("tab", { name: "Cues" }).getAttribute("aria-selected")).toBe("true");
});

test("settings change the end of track choice", async () => {
  const backend = new MemoryBackend();
  const app = await openApp(sampleProject(["/music/intro.wav"]), backend);
  const dialog = await openSettings(app);
  const choice = (name: string) => dialog.getByRole("radio", { name }) as HTMLInputElement;
  expect(dialog.getByRole("group", { name: "When a track ends" })).toBeTruthy();
  expect(choice("Stop").checked).toBe(true);
  await app.user.click(choice("Play the next track"));
  expect((await saved(backend)).tracks.endOfTrack).toBe("playNext");
  await app.user.click(choice("Go to the next track and wait"));
  expect((await saved(backend)).tracks).toEqual({
    ...DEFAULT_SETTINGS.tracks,
    endOfTrack: "advance",
  });
  // The project is not touched: the choice is the computer's.
  expect(useDocument.getState().dirty).toBe(false);
  await app.user.click(dialog.getByRole("button", { name: "Restore Defaults" }));
  expect((await saved(backend)).tracks.endOfTrack).toBe("stop");
  expect(choice("Stop").checked).toBe(true);
});

test("the sections are one Tab stop, walked with the arrows, Home and End", async () => {
  const app = await openApp(sampleProject());
  const dialog = await openSettings(app, "Settings", "Cues");
  const tab = (name: string) => dialog.getByRole("tab", { name });
  const selected = () => dialog.getByRole("tab", { selected: true });
  expect(dialog.getAllByRole("tab").filter((each) => each.tabIndex === 0)).toEqual([tab("Cues")]);
  tab("Cues").focus();
  await app.user.keyboard("{ArrowDown}");
  expect(document.activeElement).toBe(tab("Tracks"));
  expect(selected()).toBe(tab("Tracks"));
  expect(tab("Tracks").tabIndex).toBe(0);
  expect(tab("Cues").tabIndex).toBe(-1);
  await app.user.keyboard("{End}");
  expect(selected()).toBe(tab("Language"));
  await app.user.keyboard("{ArrowDown}");
  expect(selected()).toBe(tab("Cues"));
  await app.user.keyboard("{ArrowUp}");
  expect(selected()).toBe(tab("Language"));
  await app.user.keyboard("{Home}");
  expect(document.activeElement).toBe(tab("Cues"));
});
