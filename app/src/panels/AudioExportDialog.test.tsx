import { act, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { MemoryBackend } from "../backend/memory";
import { useDocument } from "../document/store";
import { trackLength } from "../project/mediaCache";
import { useSession } from "../project/session";
import { resetShowMode, setShowMode } from "../show/showMode";
import { openApp, sampleProject } from "../test/app";

beforeEach(() => {
  resetShowMode();
});

const MENU = "Project menu";

async function openTrack(paths: (string | null)[] = ["/music/a.wav"]) {
  const backend = new MemoryBackend();
  const app = await openApp(sampleProject(paths), backend);
  return { ...app, backend };
}

async function openMenu(user: Awaited<ReturnType<typeof openTrack>>["user"]) {
  await user.click(screen.getByRole("button", { name: MENU }));
}

const item = (name: string) => screen.getByRole("menuitem", { name }) as HTMLButtonElement;

// The items turn on once the track's audio is read; wait for that, then open the menu once,
// instead of opening and closing it again on every retry.
async function ready(user: Awaited<ReturnType<typeof openTrack>>["user"]) {
  const id = useDocument.getState().document.tracks[0]?.id ?? "";
  await waitFor(() => expect(trackLength(id)).not.toBeNull());
  await openMenu(user);
  expect(item("Export Audio File: LTC only…").disabled).toBe(false);
}

test("the menu has Export Audio File with three choices", async () => {
  const { user } = await openTrack();
  await ready(user);
  for (const name of ["LTC only…", "LTC left…", "LTC right…"]) {
    expect(item(`Export Audio File: ${name}`).disabled).toBe(false);
  }
});

test("the save dialog suggests a name from the track", async () => {
  const { user, backend } = await openTrack();
  const pick = vi.spyOn(backend, "pickAudioSavePath").mockResolvedValue(null);
  await ready(user);
  for (const [choice, name] of [
    ["LTC only…", "a LTC.wav"],
    ["LTC left…", "a LTC left.wav"],
    ["LTC right…", "a LTC right.wav"],
  ] as const) {
    await user.click(item(`Export Audio File: ${choice}`));
    await waitFor(() => expect(pick).toHaveBeenLastCalledWith(name));
    await openMenu(user);
  }
  // A cancelled save dialog starts nothing.
  expect(backend.exports()).toEqual([]);
});

test("the request carries the track, the layout, the LTC level and the path", async () => {
  const { user, backend } = await openTrack();
  vi.spyOn(backend, "pickAudioSavePath").mockResolvedValue("/out/a LTC left.wav");
  await ready(user);
  await user.click(item("Export Audio File: LTC left…"));
  await waitFor(() => expect(backend.exports()).toHaveLength(1));
  expect(backend.exports()[0]).toMatchObject({
    layout: "ltcLeft",
    ltcLevelDbfs: -18,
    outPath: "/out/a LTC left.wav",
    track: { mediaPath: "/music/a.wav", sampleRate: 48000, frameRate: "30", offsetFrames: 0 },
  });
});

test("progress and cancel", async () => {
  const { user, backend } = await openTrack();
  vi.spyOn(backend, "pickAudioSavePath").mockResolvedValue("/out/a LTC.wav");
  const release = backend.holdExports();
  await ready(user);
  await user.click(item("Export Audio File: LTC only…"));
  const dialog = within(await screen.findByRole("dialog"));
  await waitFor(() => expect(dialog.getByRole("progressbar")).toBeTruthy());
  await user.click(dialog.getByRole("button", { name: "Cancel" }));
  act(() => release());
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  // A cancel is not an error.
  expect(useSession.getState().notice).toBeNull();
});

test("once every sample is written the file goes to disk and cannot be cancelled", async () => {
  const { user, backend } = await openTrack();
  vi.spyOn(backend, "pickAudioSavePath").mockResolvedValue("/out/a LTC.wav");
  const cancel = vi.spyOn(backend, "cancelAudioExport");
  const release = backend.holdExportsAtEnd();
  await ready(user);
  await user.click(item("Export Audio File: LTC only…"));
  const dialog = within(await screen.findByRole("dialog"));
  expect(await dialog.findByText("Writing the file to disk…")).toBeTruthy();
  expect((dialog.getByRole("button", { name: "Cancel" }) as HTMLButtonElement).disabled).toBe(true);
  await user.keyboard("{Escape}");
  expect(cancel).not.toHaveBeenCalled();
  act(() => release());
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(useSession.getState().notice).toMatchObject({ kind: "info", key: "audioExport.done" });
});

test("a finished export closes the dialog and says what was written", async () => {
  const { user, backend } = await openTrack();
  vi.spyOn(backend, "pickAudioSavePath").mockResolvedValue("/out/a LTC.wav");
  await ready(user);
  await user.click(item("Export Audio File: LTC only…"));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(useSession.getState().notice).toMatchObject({ kind: "info", key: "audioExport.done" });
});

test("a track without playable music cannot export", async () => {
  const { user } = await openTrack([null]);
  await openMenu(user);
  expect(item("Export Audio File: LTC only…").disabled).toBe(true);
  expect(screen.getByText("Export Audio File needs a track with music to play.")).toBeTruthy();
});

test.each([
  ["io", "The file could not be read or written."],
  ["notFound", "The audio file was not found."],
  ["busy", "Another audio export is still running."],
  ["tooLarge", "The file would pass 4 GB, more than a WAV file can hold."],
] as const)("an %s error shows a line", async (code, text) => {
  const { user, backend } = await openTrack();
  vi.spyOn(backend, "pickAudioSavePath").mockResolvedValue("/out/a LTC.wav");
  backend.failNextExport({ code, message: "disk said no" });
  await ready(user);
  await user.click(item("Export Audio File: LTC only…"));
  const dialog = within(await screen.findByRole("dialog"));
  expect(await dialog.findByText(new RegExp(text.replace(/[.]/g, "\\.")))).toBeTruthy();
  await user.click(dialog.getByRole("button", { name: "Close" }));
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("export works in Show Mode", async () => {
  const { user, backend } = await openTrack();
  vi.spyOn(backend, "pickAudioSavePath").mockResolvedValue("/out/a LTC.wav");
  await ready(user);
  await user.keyboard("{Escape}");
  await act(() => setShowMode(true));
  await openMenu(user);
  expect(item("Export Audio File: LTC only…").disabled).toBe(false);
  await user.click(item("Export Audio File: LTC only…"));
  await waitFor(() => expect(backend.exports()).toHaveLength(1));
});

test("unmounting a running export cancels it", async () => {
  const { user, backend, view } = await openTrack();
  vi.spyOn(backend, "pickAudioSavePath").mockResolvedValue("/out/a LTC.wav");
  const cancel = vi.spyOn(backend, "cancelAudioExport");
  const release = backend.holdExports();
  await ready(user);
  await user.click(item("Export Audio File: LTC only…"));
  await screen.findByRole("progressbar");
  view.unmount();
  expect(cancel).toHaveBeenCalledTimes(1);
  release();
});

test("unmounting after it finished does not cancel", async () => {
  const { user, backend, view } = await openTrack();
  vi.spyOn(backend, "pickAudioSavePath").mockResolvedValue("/out/a LTC.wav");
  const cancel = vi.spyOn(backend, "cancelAudioExport");
  await ready(user);
  await user.click(item("Export Audio File: LTC only…"));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  view.unmount();
  expect(cancel).not.toHaveBeenCalled();
});

test("unmounting while the save dialog is open does not cancel", async () => {
  const { user, backend, view } = await openTrack();
  vi.spyOn(backend, "pickAudioSavePath").mockReturnValue(new Promise(() => {}));
  const cancel = vi.spyOn(backend, "cancelAudioExport");
  await ready(user);
  await user.click(item("Export Audio File: LTC only…"));
  view.unmount();
  expect(cancel).not.toHaveBeenCalled();
});

test("a running export keeps its track when the selection goes away", async () => {
  const { user, backend } = await openTrack(["/music/a.wav", "/music/b.wav"]);
  vi.spyOn(backend, "pickAudioSavePath").mockResolvedValue("/out/a LTC.wav");
  const cancel = vi.spyOn(backend, "cancelAudioExport");
  const release = backend.holdExports();
  await ready(user);
  const first = useDocument.getState().selectedTrackId;
  await user.click(item("Export Audio File: LTC only…"));
  await screen.findByRole("progressbar");
  // The engine moving on to another track, or none for a moment, must not end the export.
  act(() => useDocument.getState().selectTrack(null));
  expect(screen.getByRole("progressbar")).toBeTruthy();
  expect(cancel).not.toHaveBeenCalled();
  act(() =>
    useDocument.getState().selectTrack(useDocument.getState().document.tracks[1]?.id ?? null),
  );
  expect(screen.getByRole("progressbar")).toBeTruthy();
  act(() => release());
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(cancel).not.toHaveBeenCalled();
  expect(backend.exports()[0]?.track.id).toBe(first);
  expect(useSession.getState().notice).toMatchObject({ key: "audioExport.done" });
});

test("a name picked with its ending may replace a file; an ending added by Cuebo may not", async () => {
  const { user, backend } = await openTrack();
  const pick = vi.spyOn(backend, "pickAudioSavePath");
  backend.seedAudioFile("/out/a LTC.wav");
  await ready(user);
  pick.mockResolvedValue("/out/a LTC.wav");
  await user.click(item("Export Audio File: LTC only…"));
  await waitFor(() => expect(backend.exports()).toHaveLength(1));
  expect(backend.exports()[0]).toMatchObject({ outPath: "/out/a LTC.wav", overwrite: true });
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());

  pick.mockResolvedValue("/out/b LTC");
  await openMenu(user);
  await user.click(item("Export Audio File: LTC only…"));
  await waitFor(() => expect(backend.exports()).toHaveLength(2));
  expect(backend.exports()[1]).toMatchObject({ outPath: "/out/b LTC.wav", overwrite: false });
});

test("an ending added by Cuebo that hits a file reports it and leaves the file alone", async () => {
  const { user, backend } = await openTrack();
  vi.spyOn(backend, "pickAudioSavePath").mockResolvedValue("/out/a LTC");
  backend.seedAudioFile("/out/a LTC.wav");
  await ready(user);
  await user.click(item("Export Audio File: LTC only…"));
  const dialog = within(await screen.findByRole("dialog"));
  expect(
    await dialog.findByText("A file named a LTC.wav is already there. Choose another name."),
  ).toBeTruthy();
  expect(backend.exports()).toEqual([]);
  expect(backend.hasAudioFile("/out/a LTC.wav")).toBe(true);
  await user.click(dialog.getByRole("button", { name: "Close" }));
  expect(screen.queryByRole("dialog")).toBeNull();
});
