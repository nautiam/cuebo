import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { MemoryBackend } from "../backend/memory";
import { type Cue, DEFAULT_SETTINGS, type ProjectDocument } from "../backend/port";
import { useDocument } from "../document/store";
import { useSession } from "../project/session";
import { updateSection } from "../settings/store";
import { runAction } from "../shortcuts/actions";
import { DEFAULT_KEYMAP } from "../shortcuts/keymap";
import { resetShowMode, setShowMode } from "../show/showMode";
import { sampleProject, startApp } from "../test/app";
import { useUi } from "./ui";

type App = Awaited<ReturnType<typeof startApp>>;

async function newProject(backend = new MemoryBackend(), language: "en" | "vi" = "en") {
  const app = await startApp(backend, language);
  await app.user.click(
    screen.getByRole("button", { name: language === "en" ? "New Project" : "Dự án mới" }),
  );
  return app;
}

async function openProject(doc: ProjectDocument, backend = new MemoryBackend()) {
  backend.seedProject("/shows/a.cuebo", doc);
  const app = await startApp(backend);
  await act(() => app.services.lifecycle.openProject("/shows/a.cuebo"));
  return app;
}

function withCues(doc: ProjectDocument, frames: number[]): ProjectDocument {
  const cues: Cue[] = frames.map((frame, i) => ({
    id: `cue-${i}`,
    trackId: doc.tracks[0]?.id ?? "",
    frame,
    typeId: doc.cueTypes[0]?.id ?? "",
    label: "",
    number: null,
    fadeUp: null,
    fadeDown: null,
    fadeToNext: false,
    note: "",
    trigger: null,
    osc: "",
    command: "",
  }));
  return { ...doc, cues };
}

const rows = () => screen.queryAllByRole("option");
const names = () => useDocument.getState().document.tracks.map((track) => track.name);

async function editSelected(app: App) {
  await app.user.click(screen.getByRole("button", { name: "Edit" }));
  return screen.findByRole("dialog");
}

test("dropping two audio files adds two tracks named after them, in file-name order", async () => {
  const { backend, user } = await newProject();
  act(() => backend.dropFiles(["/music/b closing.WAV", "/music/A opening.mp3"]));
  await user.click(await screen.findByRole("button", { name: "No LTC" }));
  expect(rows().map((row) => row.textContent)).toEqual(["1A opening", "2b closing"]);
  expect(useDocument.getState().document.tracks[0]?.media.main?.absolutePath).toBe(
    "/music/A opening.mp3",
  );
  act(() => useDocument.getState().undo());
  expect(rows()).toHaveLength(0);
  expect(screen.getByText("Drop audio files here to add tracks")).toBeTruthy();
});

test("dropped files with other extensions are skipped and counted in a notice", async () => {
  const { backend, user } = await newProject();
  act(() => backend.dropFiles(["/m/a.wav", "/m/cover.jpg", "/m/notes.txt", "/m/noext"]));
  await user.click(await screen.findByRole("button", { name: "No LTC" }));
  expect(names()).toEqual(["a"]);
  expect(screen.getByRole("status").textContent).toContain(
    "3 files were skipped because they are not audio.",
  );
  await user.click(screen.getByRole("button", { name: "Dismiss" }));
  act(() => backend.dropFiles(["/m/cover.jpg"]));
  expect(screen.getByRole("status").textContent).toContain(
    "1 file was skipped because it is not audio.",
  );
  expect(names()).toEqual(["a"]);
});

test("New Track opens the dialog with the settings defaults", async () => {
  const backend = new MemoryBackend();
  await backend.saveSettings({
    ...DEFAULT_SETTINGS,
    trackDefaults: { frameRate: "25", preRollSeconds: 5 },
  });
  const { user } = await newProject(backend);
  await user.click(screen.getByRole("button", { name: "New Track" }));
  const dialog = within(await screen.findByRole("dialog"));
  expect((dialog.getByLabelText("Frame rate") as HTMLSelectElement).value).toBe("25");
  expect((dialog.getByLabelText("Offset") as HTMLInputElement).value).toBe("00:00:00:00");
  expect((dialog.getByLabelText("Pre-roll (seconds)") as HTMLInputElement).value).toBe("5");
  await user.click(dialog.getByRole("button", { name: "Add Track" }));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(useDocument.getState().document.tracks[0]).toMatchObject({
    name: "Track 1",
    frameRate: "25",
    preRollSeconds: 5,
    offsetFrames: 0,
  });
});

test("a new track can take its name and file from the dialog", async () => {
  const { user, backend } = await newProject();
  await user.click(screen.getByRole("button", { name: "New Track" }));
  const dialog = within(await screen.findByRole("dialog"));
  backend.queuePick("/music/Mở màn.flac");
  await user.click(dialog.getByRole("button", { name: "Choose File…" }));
  expect(await dialog.findByText("Mở màn.flac")).toBeTruthy();
  expect((dialog.getByLabelText("Name") as HTMLInputElement).placeholder).toBe("Mở màn");
  await user.click(dialog.getByRole("button", { name: "Add Track" }));
  expect(useDocument.getState().document.tracks[0]).toMatchObject({
    name: "Mở màn",
    media: { main: { absolutePath: "/music/Mở màn.flac" } },
  });
  expect(useDocument.getState().canUndo).toBe(true);
  act(() => useDocument.getState().undo());
  expect(names()).toEqual([]);
});

test("an offset that names a dropped frame is refused with the reason", async () => {
  const app = await openProject(sampleProject([null]));
  const dialog = within(await editSelected(app));
  await app.user.selectOptions(dialog.getByLabelText("Frame rate"), "29.97");
  const offset = dialog.getByLabelText("Offset");
  await app.user.clear(offset);
  await app.user.type(offset, "00:01:00:00");
  expect(dialog.getByText("Drop-frame timecode skips this frame number.")).toBeTruthy();
  expect((dialog.getByRole("button", { name: "Done" }) as HTMLButtonElement).disabled).toBe(true);
  await app.user.clear(offset);
  await app.user.type(offset, "00:01:00:02");
  expect((dialog.getByRole("button", { name: "Done" }) as HTMLButtonElement).disabled).toBe(false);
});

test("an offset beyond 23:59:59 or in the wrong form is refused", async () => {
  const app = await openProject(sampleProject([null]));
  const dialog = within(await editSelected(app));
  const offset = dialog.getByLabelText("Offset");
  await app.user.clear(offset);
  await app.user.type(offset, "24:00:00:00");
  expect(
    dialog.getByText(
      "Each field must be in range: up to 23:59:59 and one frame below the frame rate.",
    ),
  ).toBeTruthy();
  await app.user.clear(offset);
  await app.user.type(offset, "1 hour");
  expect(dialog.getByText("Write the offset as HH:MM:SS:FF.")).toBeTruthy();
  expect((dialog.getByRole("button", { name: "Done" }) as HTMLButtonElement).disabled).toBe(true);
});

test("a pre-roll outside 0 to 3600 is refused", async () => {
  const app = await openProject(sampleProject([null]));
  const dialog = within(await editSelected(app));
  const preRoll = dialog.getByLabelText("Pre-roll (seconds)");
  for (const bad of ["-1", "3601", "abc", ""]) {
    await app.user.clear(preRoll);
    if (bad) await app.user.type(preRoll, bad);
    expect(dialog.getByText("Pre-roll must be between 0 and 3600 seconds.")).toBeTruthy();
    expect((dialog.getByRole("button", { name: "Done" }) as HTMLButtonElement).disabled).toBe(true);
  }
});

test("changing the frame rate in the dialog keeps the offset shown", async () => {
  const app = await openProject(sampleProject([null]));
  const dialog = within(await editSelected(app));
  const offset = dialog.getByLabelText("Offset") as HTMLInputElement;
  await app.user.clear(offset);
  await app.user.type(offset, "01:00:00:29");
  await app.user.selectOptions(dialog.getByLabelText("Frame rate"), "25");
  expect(offset.value).toBe("01:00:00:24");
  await app.user.click(dialog.getByRole("button", { name: "Done" }));
  expect(useDocument.getState().document.tracks[0]).toMatchObject({
    frameRate: "25",
    offsetFrames: 90024,
  });
});

test("editing the frame rate of a track with cues keeps them in place and is one undo step", async () => {
  const app = await openProject(withCues(sampleProject([null]), [300, 1800]));
  const dialog = within(await editSelected(app));
  await app.user.clear(dialog.getByLabelText("Name"));
  await app.user.type(dialog.getByLabelText("Name"), "Finale");
  await app.user.selectOptions(dialog.getByLabelText("Frame rate"), "25");
  await app.user.click(dialog.getByRole("button", { name: "Done" }));
  const after = useDocument.getState().document;
  expect(after.cues.map((cue) => cue.frame)).toEqual([250, 1500]);
  expect(after.tracks[0]).toMatchObject({ name: "Finale", frameRate: "25" });

  act(() => useDocument.getState().undo());
  const undone = useDocument.getState().document;
  expect(undone.cues.map((cue) => cue.frame)).toEqual([300, 1800]);
  expect(undone.tracks[0]).toMatchObject({ name: "Track 1", frameRate: "30" });
  expect(useDocument.getState().canUndo).toBe(false);
});

test("closing the dialog without Done changes nothing", async () => {
  const app = await openProject(sampleProject([null]));
  const dialog = within(await editSelected(app));
  await app.user.type(dialog.getByLabelText("Name"), " changed");
  await app.user.click(dialog.getByRole("button", { name: "Cancel" }));
  expect(names()).toEqual(["Track 1"]);
  expect(useDocument.getState().dirty).toBe(false);
});

test("dragging a track to another row reorders it", async () => {
  await openProject(sampleProject([null, null, null]));
  const [first] = rows();
  if (!first) throw new Error("no rows");
  fireEvent.pointerDown(first, { button: 0, clientY: 10 });
  fireEvent.pointerMove(window, { clientY: 10 + 2 * 28 });
  fireEvent.pointerUp(window, { clientY: 10 + 2 * 28 });
  expect(names()).toEqual(["Track 2", "Track 3", "Track 1"]);
  expect(rows().map((row) => row.textContent)).toEqual(["1Track 2", "2Track 3", "3Track 1"]);
});

test("a click without a drag only selects", async () => {
  const app = await openProject(sampleProject([null, null]));
  const second = rows()[1];
  if (!second) throw new Error("no rows");
  await app.user.click(second);
  expect(second.getAttribute("aria-selected")).toBe("true");
  expect(names()).toEqual(["Track 1", "Track 2"]);
  expect(useDocument.getState().dirty).toBe(false);
});

test("renaming in place applies on Enter and cancels on Escape", async () => {
  const app = await openProject(sampleProject([null]));
  await app.user.dblClick(within(screen.getByRole("listbox")).getByText("Track 1"));
  const box = screen.getByRole("textbox", { name: "Track name" });
  await app.user.clear(box);
  await app.user.type(box, "Opening{Enter}");
  expect(names()).toEqual(["Opening"]);

  await app.user.dblClick(within(screen.getByRole("listbox")).getByText("Opening"));
  await app.user.type(screen.getByRole("textbox", { name: "Track name" }), " draft{Escape}");
  expect(names()).toEqual(["Opening"]);
  expect(screen.queryByRole("textbox", { name: "Track name" })).toBeNull();

  await app.user.dblClick(within(screen.getByRole("listbox")).getByText("Opening"));
  await app.user.clear(screen.getByRole("textbox", { name: "Track name" }));
  await app.user.keyboard("{Enter}");
  expect(names()).toEqual(["Opening"]);
});

test("deleting a track asks first and names how many cues go with it", async () => {
  const app = await openProject(withCues(sampleProject([null, null]), [10, 20]));
  await app.user.click(rows()[0] as HTMLElement);
  const dialog = within(await editSelected(app));
  await app.user.click(dialog.getByRole("button", { name: "Delete Track" }));
  expect(screen.getByText("Delete Track 1 and its 2 cues?")).toBeTruthy();
  expect(names()).toHaveLength(2);
  await app.user.click(screen.getByRole("button", { name: "Delete" }));
  expect(names()).toEqual(["Track 2"]);
  expect(useDocument.getState().document.cues).toEqual([]);
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("a track with missing media offers to relink and clears the warning once relinked", async () => {
  const backend = new MemoryBackend();
  backend.markMediaMissing("/music/old.wav");
  const app = await openProject(sampleProject(["/music/old.wav"]), backend);
  await app.user.click(screen.getByRole("button", { name: "Locate the audio file for old" }));
  const dialog = within(await screen.findByRole("dialog"));
  expect(dialog.getByText("/music/old.wav")).toBeTruthy();
  backend.queuePick("/library/old.wav");
  await app.user.click(dialog.getByRole("button", { name: "Locate File…" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(screen.queryByRole("button", { name: "Locate the audio file for old" })).toBeNull();
  expect(useDocument.getState().document.tracks[0]?.media.main?.absolutePath).toBe(
    "/library/old.wav",
  );
  expect(useSession.getState().unverifiedPaths).toEqual(["/music/old.wav"]);
});

test("undoing a relink shows the track as missing again and never reads the unverified path", async () => {
  const backend = new MemoryBackend();
  backend.markMediaMissing("//server/share/old.wav");
  const analyze = vi.spyOn(backend, "analyzeMedia");
  const app = await openProject(sampleProject(["//server/share/old.wav"]), backend);
  await app.user.click(screen.getByRole("button", { name: "Locate the audio file for old" }));
  backend.queuePick("/library/old.wav");
  await app.user.click(
    within(await screen.findByRole("dialog")).getByRole("button", { name: "Locate File…" }),
  );
  await waitFor(() =>
    expect(analyze).toHaveBeenCalledWith("/library/old.wav", [], expect.anything()),
  );

  act(() => useDocument.getState().undo());
  expect(screen.getByRole("button", { name: "Locate the audio file for old" })).toBeTruthy();
  act(() => useDocument.getState().redo());
  await waitFor(() =>
    expect(screen.queryByRole("button", { name: "Locate the audio file for old" })).toBeNull(),
  );
  expect(analyze.mock.calls.map(([path]) => path)).toEqual(["/library/old.wav"]);
});

test("long names are truncated with the full name in the title attribute", async () => {
  const long = "A very long track name that cannot possibly fit in a narrow column of the window";
  const doc = sampleProject([null]);
  await openProject({ ...doc, tracks: doc.tracks.map((track) => ({ ...track, name: long })) });
  expect(within(screen.getByRole("listbox")).getByText(long).getAttribute("title")).toBe(long);
});

test("two hundred tracks render and the last one is reachable from the keyboard", async () => {
  const app = await openProject(sampleProject(Array.from({ length: 200 }, () => null)));
  expect(rows()).toHaveLength(200);
  screen.getByRole("listbox").focus();
  await app.user.keyboard("{End}");
  expect(rows()[199]?.getAttribute("aria-selected")).toBe("true");
  await app.user.keyboard("{ArrowUp}");
  expect(rows()[198]?.getAttribute("aria-selected")).toBe("true");
  await app.user.keyboard("{Home}{ArrowDown}");
  expect(rows()[1]?.getAttribute("aria-selected")).toBe("true");
});

test("the list tells a screen reader which track the arrows have reached", async () => {
  const app = await openProject(sampleProject([null, null, null]));
  const list = screen.getByRole("listbox");
  list.focus();
  await app.user.keyboard("{ArrowDown}{ArrowDown}");
  const active = document.getElementById(list.getAttribute("aria-activedescendant") ?? "");
  expect(active).toBe(rows()[2]);
  expect(active?.getAttribute("aria-selected")).toBe("true");
});

test("the details panel describes the selected track", async () => {
  const backend = new MemoryBackend();
  backend.seedMedia("/music/bad.wav", { code: "unsupportedMedia", message: "x" });
  backend.markMediaMissing("/music/gone.wav");
  const app = await openProject(
    sampleProject(["/music/song.wav", "/music/bad.wav", "/music/gone.wav", null]),
    backend,
  );
  const details = within(screen.getByTestId("lower-panel"));
  await details.findByText("1:00");
  expect(details.getByText("song.wav")).toBeTruthy();
  expect(details.getByText("48 kHz, stereo")).toBeTruthy();
  expect(details.getByText("30 FPS")).toBeTruthy();
  expect(details.getByText("00:00:00:00")).toBeTruthy();

  await app.user.click(rows()[1] as HTMLElement);
  await details.findByText("This audio format is not supported.");
  await app.user.click(rows()[2] as HTMLElement);
  expect(details.getByText("The audio file was not found.")).toBeTruthy();
  await app.user.click(rows()[3] as HTMLElement);
  expect(details.getByText("No audio file")).toBeTruthy();
});

test("the details panel says when a track's file has no audio", async () => {
  const backend = new MemoryBackend();
  backend.seedMedia("/music/silent.wav", { code: "noAudio", message: "x" });
  await openProject(sampleProject(["/music/silent.wav"]), backend);
  const details = within(screen.getByTestId("lower-panel"));
  expect(await details.findByText("This file has no audio.")).toBeTruthy();
});

test("the track panel is in Vietnamese when the language is", async () => {
  const { user } = await newProject(new MemoryBackend(), "vi");
  expect(screen.getByText("Thả file nhạc vào đây để thêm track")).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Track mới" }));
  const dialog = within(await screen.findByRole("dialog"));
  expect(dialog.getByLabelText("Offset")).toBeTruthy();
  expect(dialog.getByLabelText("Frame rate")).toBeTruthy();
  expect(dialog.getByLabelText("Tên")).toBeTruthy();
  expect(dialog.getByRole("button", { name: "Thêm track" })).toBeTruthy();
});

test("Duplicate Track in the dialog adds a copy named after the original and selects it", async () => {
  const doc = withCues(sampleProject(["/music/intro.wav", "/music/outro.wav"]), [30, 60]);
  const app = await openProject(doc);
  const dialog = within(await editSelected(app));
  await app.user.click(dialog.getByRole("button", { name: "Duplicate Track" }));
  expect(names()).toEqual(["intro", "intro copy", "outro"]);
  const copy = useDocument.getState().document.tracks[1];
  expect(useDocument.getState().selectedTrackId).toBe(copy?.id);
  expect(useDocument.getState().document.cues.filter((c) => c.trackId === copy?.id)).toHaveLength(
    2,
  );
  expect((screen.getByLabelText("Name") as HTMLInputElement).value).toBe("intro copy");
});

test("a duplicate is named in the app's language", async () => {
  const backend = new MemoryBackend();
  backend.seedProject("/shows/a.cuebo", sampleProject(["/music/intro.wav"]));
  const app = await startApp(backend, "vi");
  await act(() => app.services.lifecycle.openProject("/shows/a.cuebo"));
  await app.user.click(screen.getByRole("button", { name: "Sửa" }));
  const dialog = within(await screen.findByRole("dialog"));
  await app.user.click(dialog.getByRole("button", { name: "Nhân đôi track" }));
  expect(names()).toEqual(["intro", "intro (bản sao)"]);
});

test("Previous Track and Next Track in the dialog apply the fields and move on", async () => {
  const app = await openProject(sampleProject(["/music/a.wav", "/music/b.wav", "/music/c.wav"]));
  const dialog = within(await editSelected(app));
  expect(
    (dialog.getByRole("button", { name: "Previous Track" }) as HTMLButtonElement).disabled,
  ).toBe(true);
  const name = () => screen.getByLabelText("Name") as HTMLInputElement;
  await app.user.clear(name());
  await app.user.type(name(), "Opening");
  await app.user.click(dialog.getByRole("button", { name: "Next Track" }));
  expect(names()).toEqual(["Opening", "b", "c"]);
  expect(name().value).toBe("b");
  expect(useDocument.getState().selectedTrackId).toBe(
    useDocument.getState().document.tracks[1]?.id,
  );

  const preRoll = screen.getByLabelText("Pre-roll (seconds)");
  await app.user.clear(preRoll);
  await app.user.type(preRoll, "9999");
  await app.user.click(screen.getByRole("button", { name: "Next Track" }));
  expect(name().value).toBe("b");
  expect(screen.getByText("Pre-roll must be between 0 and 3600 seconds.")).toBeTruthy();

  await app.user.clear(preRoll);
  await app.user.type(preRoll, "1");
  await app.user.click(screen.getByRole("button", { name: "Previous Track" }));
  expect(name().value).toBe("Opening");
  expect(useDocument.getState().document.tracks[1]?.preRollSeconds).toBe(1);
});

test("track numbering follows the setting", async () => {
  await openProject(sampleProject(["/music/intro.wav"]));
  const row = () => screen.getByRole("option", { name: /intro/ });
  const shown = () => ({
    number: row().querySelector(".track-number")?.textContent ?? null,
    name: row().querySelector(".track-name")?.textContent ?? null,
  });
  expect(shown()).toEqual({ number: "1", name: "intro" });
  await act(() => updateSection("tracks", { numbering: "numberOnly" }));
  expect(shown()).toEqual({ number: "1", name: null });
  await act(() => updateSection("tracks", { numbering: "nameOnly" }));
  expect(shown()).toEqual({ number: null, name: "intro" });
});

test("the track dialog offers the settings choice first and names it", async () => {
  const backend = new MemoryBackend();
  await backend.saveSettings({
    ...DEFAULT_SETTINGS,
    tracks: { ...DEFAULT_SETTINGS.tracks, endOfTrack: "playNext" },
  });
  const app = await openProject(sampleProject(["/music/intro.wav", "/music/outro.wav"]), backend);
  const details = within(screen.getByTestId("lower-panel"));
  expect(details.getByText("Play the next track")).toBeTruthy();

  const dialog = within(await editSelected(app));
  const choice = dialog.getByLabelText("When a track ends") as HTMLSelectElement;
  expect([...choice.options].map((option) => [option.value, option.textContent])).toEqual([
    ["", "As in Settings (Play the next track)"],
    ["stop", "Stop"],
    ["playNext", "Play the next track"],
    ["advance", "Go to the next track and wait"],
  ]);
  expect(choice.value).toBe("");
  await app.user.selectOptions(choice, "advance");
  await app.user.click(dialog.getByRole("button", { name: "Done" }));
  const [first, second] = useDocument.getState().document.tracks;
  expect(first?.endOfTrack).toBe("advance");
  expect(second?.endOfTrack).toBeNull();
  expect(details.getByText("Go to the next track and wait")).toBeTruthy();
  // One undo step, and back to following the settings.
  act(() => useDocument.getState().undo());
  expect(useDocument.getState().document.tracks[0]?.endOfTrack).toBeNull();

  // Done without a change is not an edit; a new track starts on the settings choice.
  const again = within(await editSelected(app));
  const steps = useDocument.getState().history.past.length;
  await app.user.click(again.getByRole("button", { name: "Done" }));
  expect(useDocument.getState().history.past.length).toBe(steps);
  await app.user.click(screen.getByRole("button", { name: "New Track" }));
  const fresh = within(await screen.findByRole("dialog"));
  expect((fresh.getByLabelText("When a track ends") as HTMLSelectElement).value).toBe("");
  await app.user.click(fresh.getByRole("button", { name: "Add Track" }));
  expect(useDocument.getState().document.tracks.at(-1)?.endOfTrack).toBeNull();
});

async function chooseEditAll(app: App) {
  await app.user.click(screen.getByRole("button", { name: "Project menu" }));
  return screen.getByRole("menuitem", { name: "Edit All Tracks…" }) as HTMLButtonElement;
}

test("Edit All Tracks… opens the first track, whichever is selected, and Next Track goes on", async () => {
  const app = await openProject(sampleProject(["/music/a.wav", "/music/b.wav", "/music/c.wav"]));
  act(() =>
    useDocument.getState().selectTrack(useDocument.getState().document.tracks[2]?.id ?? null),
  );
  await app.user.click(await chooseEditAll(app));
  const dialog = within(await screen.findByRole("dialog"));
  const name = () => screen.getByLabelText("Name") as HTMLInputElement;
  expect(name().value).toBe("a");
  await app.user.click(dialog.getByRole("button", { name: "Next Track" }));
  expect(name().value).toBe("b");
});

test("Edit All Tracks… is off with no track, and has no key", async () => {
  const app = await openProject(sampleProject([]));
  expect((await chooseEditAll(app)).disabled).toBe(true);
  act(() => runAction("editAllTracks", app.services));
  expect(useUi.getState().trackDialog).toBeNull();
  expect(DEFAULT_KEYMAP.editAllTracks).toEqual([]);
  await app.user.keyboard("{Escape}");
});

test("Edit All Tracks… in the project menu is off in Show Mode", async () => {
  const app = await openProject(sampleProject(["/music/a.wav"]));
  expect((await chooseEditAll(app)).disabled).toBe(false);
  await app.user.keyboard("{Escape}");
  await act(() => setShowMode(true));
  expect((await chooseEditAll(app)).disabled).toBe(true);
  await app.user.keyboard("{Escape}");
  act(() => runAction("editAllTracks", app.services));
  expect(useUi.getState().trackDialog).toBeNull();
  act(() => resetShowMode());
});

test("the macOS menu's Edit All Tracks… opens the first track", async () => {
  const backend = new MemoryBackend();
  const app = await openProject(sampleProject(["/music/a.wav", "/music/b.wav"]), backend);
  act(() =>
    useDocument.getState().selectTrack(useDocument.getState().document.tracks[1]?.id ?? null),
  );
  act(() => backend.chooseMenuItem("editAllTracks"));
  await screen.findByRole("dialog");
  expect((screen.getByLabelText("Name") as HTMLInputElement).value).toBe("a");
  await app.user.keyboard("{Escape}");
});

test("the macOS menu does nothing for an unknown item, over an open dialog, or in Show Mode", async () => {
  const backend = new MemoryBackend();
  const app = await openProject(sampleProject(["/music/a.wav", "/music/b.wav"]), backend);
  act(() => backend.chooseMenuItem("bogus"));
  expect(useUi.getState().trackDialog).toBeNull();

  // The second track's dialog is open: the menu item does not move it to the first.
  const second = useDocument.getState().document.tracks[1]?.id ?? "";
  act(() => useUi.setState({ trackDialog: { kind: "edit", trackId: second } }));
  await screen.findByRole("dialog");
  act(() => backend.chooseMenuItem("editAllTracks"));
  expect(useUi.getState().trackDialog).toEqual({ kind: "edit", trackId: second });
  await app.user.keyboard("{Escape}");
  expect(useUi.getState().trackDialog).toBeNull();

  await act(() => setShowMode(true));
  act(() => backend.chooseMenuItem("editAllTracks"));
  expect(useUi.getState().trackDialog).toBeNull();
  act(() => resetShowMode());
});

test("Enter in the New Track dialog adds the track", async () => {
  const { user } = await newProject();
  await user.click(screen.getByRole("button", { name: "New Track" }));
  const dialog = within(await screen.findByRole("dialog"));
  await user.type(dialog.getByLabelText("Name"), "Intro{Enter}");
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(names()).toEqual(["Intro"]);
});

test("Enter in an edited track presses Done, never Delete Track, and nothing while Done is off", async () => {
  const app = await openProject(sampleProject([null]));
  let dialog = within(await editSelected(app));
  await app.user.selectOptions(dialog.getByLabelText("Frame rate"), "29.97");
  const offset = dialog.getByLabelText("Offset");
  await app.user.clear(offset);
  await app.user.type(offset, "00:01:00:00{Enter}");
  expect(screen.getByRole("dialog")).toBeTruthy();
  await app.user.keyboard("{Escape}");
  dialog = within(await editSelected(app));
  const name = dialog.getByLabelText("Name");
  await app.user.clear(name);
  await app.user.type(name, "Renamed{Enter}");
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(names()).toEqual(["Renamed"]);
});
