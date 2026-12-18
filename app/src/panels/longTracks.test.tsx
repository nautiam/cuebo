import { act, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { MEMORY_STATUS, MemoryAudio, MemoryBackend } from "../backend/memory";
import { useSettings } from "../settings/store";
import { setShowMode } from "../show/showMode";
import { openApp, sampleProject } from "../test/app";
import { useEngineStatus } from "../transport/engineStatus";
import { formatBytes } from "./AudioSettings";

class WithAudio extends MemoryBackend {
  override readonly audio = new MemoryAudio();
}

class FakeResizeObserver {
  observe() {}
  unobserve() {}
  disconnect() {}
}

beforeEach(() => {
  vi.stubGlobal("ResizeObserver", FakeResizeObserver);
});

afterEach(async () => {
  vi.useRealTimers();
  await act(() => setShowMode(false));
});

const bar = () => within(screen.getByTestId("transport-bar"));
const playButton = () => bar().getByRole("button", { name: "Play" }) as HTMLButtonElement;

async function openTrack(before?: (audio: MemoryAudio) => void) {
  const backend = new WithAudio();
  before?.(backend.audio);
  const app = await openApp(sampleProject(["/music/song.wav"]), backend);
  await waitFor(() => expect(app.services.transport.getState().trackId).not.toBeNull());
  await screen.findByTestId("timeline-wave");
  return {
    ...app,
    audio: backend.audio,
    trackId: app.services.transport.getState().trackId as string,
  };
}

test("a track whose music is being prepared says how far along it is, and cannot play", async () => {
  const { audio, trackId } = await openTrack();
  expect(playButton().disabled).toBe(false);
  act(() => audio.setStatus({ preparing: { trackId, progress: 0.42 } }));
  expect(bar().getByTestId("preparing-notice").textContent).toBe("Preparing music… 42%");
  expect(playButton().disabled).toBe(true);
  expect(playButton().title).toBe("Preparing music… 42%");
  // Another track's music: this one plays.
  act(() => audio.setStatus({ preparing: { trackId: "other", progress: 0.9 } }));
  expect(bar().queryByTestId("preparing-notice")).toBeNull();
  expect(playButton().disabled).toBe(false);
  act(() => audio.setStatus({ preparing: null }));
  expect(playButton().disabled).toBe(false);
});

test("the next track's music being prepared is told before the switch", async () => {
  const { audio } = await openTrack();
  act(() => audio.setStatus({ preparing: { trackId: "other", progress: 0.4 } }));
  expect(bar().getByTestId("next-preparing-notice").textContent).toBe(
    "Next track: preparing music… 40%",
  );
  expect(playButton().disabled).toBe(false);
  act(() => audio.setStatus({ preparing: null }));
  expect(bar().queryByTestId("next-preparing-notice")).toBeNull();
});

test("a dropout shows one line for a few seconds, in Show Mode too, and only when it grows", async () => {
  // A count the engine had before the page first heard from it is not news.
  const { audio } = await openTrack((engine) => engine.setStatus({ underruns: 3 }));
  vi.useFakeTimers();
  const notice = () => bar().queryByTestId("underrun-notice");
  expect(notice()).toBeNull();
  act(() => audio.setStatus({ underruns: 4 }));
  expect(notice()?.textContent).toBe("Music dropped out: the disk could not keep up");
  expect(notice()?.getAttribute("role")).toBeNull();
  await act(() => vi.advanceTimersByTimeAsync(5000));
  expect(notice()).toBeNull();
  // A device opened again counts from zero.
  act(() => audio.setStatus({ underruns: 0 }));
  expect(notice()).toBeNull();
  await act(() => setShowMode(true));
  act(() => audio.setStatus({ underruns: 1 }));
  expect(notice()).not.toBeNull();
  // Another dropout keeps the line up for its own few seconds.
  await act(() => vi.advanceTimersByTimeAsync(3000));
  act(() => audio.setStatus({ underruns: 2 }));
  await act(() => vi.advanceTimersByTimeAsync(3000));
  expect(notice()).not.toBeNull();
  await act(() => vi.advanceTimersByTimeAsync(2000));
  expect(notice()).toBeNull();
});

async function openAudioSettings() {
  const app = await openTrack();
  await app.user.keyboard("{Control>},{/Control}");
  const dialog = within(await screen.findByRole("dialog", { name: "Settings" }));
  await app.user.click(dialog.getByRole("tab", { name: "Audio Output" }));
  return { ...app, dialog };
}

// The status comes after the engine answers: a click while still busy would be lost.
async function clearCache({ dialog, user }: Awaited<ReturnType<typeof openAudioSettings>>) {
  const button = dialog.getByRole("button", { name: "Clear cache" }) as HTMLButtonElement;
  await user.click(button);
  await waitFor(() => expect(button.disabled).toBe(false));
}

test("the cache limit is a whole number of GB from 1 to 1024, saved with the settings", async () => {
  const { dialog, user } = await openAudioSettings();
  const field = dialog.getByRole("textbox", { name: "Cache limit (GB)" }) as HTMLInputElement;
  expect(field.value).toBe("20");
  await user.clear(field);
  await user.type(field, "64{Enter}");
  expect(useSettings.getState().settings.audioOutput.cacheCapGb).toBe(64);
  await user.clear(field);
  await user.type(field, "5000{Enter}");
  expect(useSettings.getState().settings.audioOutput.cacheCapGb).toBe(1024);
  await user.clear(field);
  await user.type(field, "0{Enter}");
  expect(useSettings.getState().settings.audioOutput.cacheCapGb).toBe(1);
});

test("Clear cache says how much it removed, or why it could not", async () => {
  const settings = await openAudioSettings();
  const { dialog, audio } = settings;
  const clear = () => clearCache(settings);
  audio.cacheBytes = 3 * 1024 ** 3 + 300 * 1024 ** 2;
  await clear();
  expect(dialog.getByRole("status").textContent).toBe("Removed 3.3 GB from the cache.");
  await clear();
  expect(dialog.getByRole("status").textContent).toBe("The cache was already empty.");
  audio.cacheBytes = 512 * 1024;
  await clear();
  expect(dialog.getByRole("status").textContent).toBe("Removed 512 KB from the cache.");
  // What the engine holds for the loaded and next tracks stays, and is told.
  audio.cacheKept = 11 * 1024 ** 3;
  await clear();
  expect(dialog.getByRole("status").textContent).toBe(
    "Nothing to remove: 11 GB is kept for the loaded and next tracks.",
  );
  audio.cacheBytes = 2 * 1024 ** 3;
  await clear();
  expect(dialog.getByRole("status").textContent).toBe(
    "Removed 2 GB from the cache; 11 GB is kept for the loaded and next tracks.",
  );
  vi.spyOn(audio, "clearCache").mockRejectedValueOnce({ code: "io", message: "Permission denied" });
  await clear();
  expect(dialog.getByRole("status").textContent).toBe(
    "The cache could not be cleared. Permission denied",
  );
});

test("a track already playing keeps its Pause while the engine says it prepares", async () => {
  const { audio, trackId, services } = await openTrack();
  act(() => services.transport.play());
  act(() => audio.setStatus({ preparing: { trackId, progress: 0.5 } }));
  expect((bar().getByRole("button", { name: "Pause" }) as HTMLButtonElement).disabled).toBe(false);
});

test("sizes are told in units of 1024, rounded before the unit is picked", () => {
  expect(formatBytes(0, "en")).toBe("0 B");
  expect(formatBytes(1023, "en")).toBe("1,023 B");
  expect(formatBytes(1024, "en")).toBe("1 KB");
  expect(formatBytes(1048524, "en")).toBe("1 MB");
  expect(formatBytes(3.29 * 1024 ** 3, "en")).toBe("3.3 GB");
  expect(formatBytes(1024 ** 5, "en")).toBe("1,024 TB");
  expect(formatBytes(1.5 * 1024 ** 2, "vi")).toBe("1,5 MB");
});

test("a clear that removes only some files says what went and what is left", async () => {
  const settings = await openAudioSettings();
  const { dialog, audio } = settings;
  const clear = () => clearCache(settings);
  const status = () => dialog.getByRole("status");
  audio.cacheBytes = 1024 ** 3;
  audio.cacheKept = 4 * 1024 ** 3;
  audio.cacheFailure = "2 files in the cache could not be removed";
  await clear();
  expect(status().textContent).toBe(
    "Removed 1 GB, but some files could not be removed: 4 GB is still in the cache.",
  );
  expect(status().classList.contains("settings-status-failed")).toBe(true);
  expect(status().getAttribute("title")).toBe("2 files in the cache could not be removed");
  await clear();
  expect(status().textContent).toBe("No file could be removed: 4 GB is still in the cache.");
  expect(status().classList.contains("settings-status-failed")).toBe(true);
  // A folder that cannot be read cannot be measured either: no size is made up.
  audio.cacheKept = 0;
  audio.cacheFailure = "Permission denied (os error 13)";
  await clear();
  expect(status().textContent).toBe(
    "The cache could not be cleared. Permission denied (os error 13)",
  );
  audio.cacheBytes = 1024 ** 3;
  await clear();
  expect(status().textContent).toBe("Removed 1 GB, but some files could not be removed.");
  expect(status().classList.contains("settings-status-failed")).toBe(true);
});

test("a failed clear is told apart from a good one", async () => {
  const settings = await openAudioSettings();
  const { dialog, audio } = settings;
  vi.spyOn(audio, "clearCache").mockRejectedValueOnce({ code: "io", message: "busy" });
  await clearCache(settings);
  expect(dialog.getByRole("status").classList.contains("settings-status-failed")).toBe(true);
  await clearCache(settings);
  expect(dialog.getByRole("status").classList.contains("settings-status-failed")).toBe(false);
});

test("a new engine's first count is not news either", async () => {
  await openTrack((engine) => engine.setStatus({ underruns: 3 }));
  act(() => useEngineStatus.setState({ status: null }));
  act(() => useEngineStatus.setState({ status: { ...MEMORY_STATUS, underruns: 7 } }));
  expect(bar().queryByTestId("underrun-notice")).toBeNull();
  act(() => useEngineStatus.setState({ status: { ...MEMORY_STATUS, underruns: 8 } }));
  expect(bar().queryByTestId("underrun-notice")).not.toBeNull();
});
