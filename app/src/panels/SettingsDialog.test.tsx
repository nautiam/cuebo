import { act, screen, within } from "@testing-library/react";
import { expect, test } from "vitest";
import { MemoryBackend } from "../backend/memory";
import { DEFAULT_SETTINGS, type Settings } from "../backend/port";
import { useDocument } from "../document/store";
import { useSettings } from "../settings/store";
import { openApp, sampleProject, startApp } from "../test/app";

type App = Awaited<ReturnType<typeof startApp>>;

async function openSettings(app: App, title = "Settings") {
  await app.user.keyboard("{Control>},{/Control}");
  const dialog = await screen.findByRole("dialog", { name: title });
  return within(dialog);
}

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
