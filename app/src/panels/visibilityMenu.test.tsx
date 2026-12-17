import { act, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { MemoryBackend } from "../backend/memory";
import { shownTypes } from "../document/cueQueries";
import { useDocument } from "../document/store";
import { resetShowMode, setShowMode } from "../show/showMode";
import { openApp, sampleProject } from "../test/app";
import { cueOf } from "../test/cues";
import { useUi } from "./ui";

class FakeResizeObserver {
  observe() {}
  unobserve() {}
  disconnect() {}
}

beforeEach(() => {
  vi.stubGlobal("ResizeObserver", FakeResizeObserver);
});

afterEach(() => {
  act(() => resetShowMode());
});

type App = Awaited<ReturnType<typeof openApp>>;

async function openMenu(app: App) {
  const bar = screen.getByRole("toolbar", { name: "Cue types" });
  await app.user.click(within(bar).getByRole("button", { name: "Cue type menu" }));
}
const perTrack = () =>
  screen.getByRole("menuitemcheckbox", { name: "Cue Type Visibility Per Track" });
const reset = () => screen.getByRole("menuitem", { name: "Reset Type Visibility to Used Types" });
const copy = () => screen.getByRole("menuitem", { name: "Copy Type Visibility to All Tracks" });
const mode = () => useDocument.getState().document.cueTypeVisibility;

test("Cue Type Visibility Per Track is ticked per track, switches the mode, and undoes", async () => {
  const app = await openApp(sampleProject(["/music/a.wav"]));
  // A new project shows and hides types per track.
  expect(mode()).toBe("perTrack");
  await openMenu(app);
  expect(perTrack().getAttribute("aria-checked")).toBe("true");
  const steps = useDocument.getState().history.past.length;
  await app.user.click(perTrack());
  expect(mode()).toBe("project");
  // One step, so one undo takes it all back.
  expect(useDocument.getState().history.past.length).toBe(steps + 1);
  await openMenu(app);
  expect(perTrack().getAttribute("aria-checked")).toBe("false");
  await app.user.keyboard("{Escape}");
  act(() => useDocument.getState().undo());
  expect(mode()).toBe("perTrack");
  await openMenu(app);
  await app.user.click(perTrack());
  await openMenu(app);
  await app.user.click(perTrack());
  expect(mode()).toBe("perTrack");
});

test("Reset Type Visibility to Used Types keeps on each track only the types it has cues of", async () => {
  const base = sampleProject(["/music/a.wav", "/music/b.wav"]);
  const doc = {
    ...base,
    cues: [cueOf(base, "a", 30, 0, {}, 0), cueOf(base, "b", 30, 2, {}, 1)],
  };
  const app = await openApp(doc);
  const run = vi.spyOn(useDocument.getState(), "resetToUsedTypes");
  await openMenu(app);
  await app.user.click(reset());
  expect(run).toHaveBeenCalledTimes(1);
  const state = useDocument.getState().document;
  expect(shownTypes(state, doc.tracks[0]?.id ?? null).map((type) => type.name)).toEqual([
    "Lighting",
  ]);
  expect(shownTypes(state, doc.tracks[1]?.id ?? null).map((type) => type.name)).toEqual(["Video"]);
  // One undo step for every track: both come back at once.
  act(() => useDocument.getState().undo());
  const undone = useDocument.getState().document;
  expect(shownTypes(undone, doc.tracks[0]?.id ?? null)).toHaveLength(7);
  expect(shownTypes(undone, doc.tracks[1]?.id ?? null)).toHaveLength(7);
});

test("Show Mode locks both items", async () => {
  const app = await openApp(sampleProject(["/music/a.wav"]));
  await act(() => setShowMode(true));
  await openMenu(app);
  expect((perTrack() as HTMLButtonElement).disabled).toBe(true);
  expect((reset() as HTMLButtonElement).disabled).toBe(true);
});

test("the macOS menu switches the mode and resets to used types, one undo step each", async () => {
  const backend = new MemoryBackend();
  const base = sampleProject(["/music/a.wav"]);
  await openApp({ ...base, cues: [cueOf(base, "a", 30, 0, {}, 0)] }, backend);
  const trackId = useDocument.getState().document.tracks[0]?.id ?? null;
  act(() => backend.chooseMenuItem("togglePerTrackVisibility"));
  expect(mode()).toBe("project");
  act(() => backend.chooseMenuItem("togglePerTrackVisibility"));
  expect(mode()).toBe("perTrack");
  act(() => backend.chooseMenuItem("resetToUsedTypes"));
  const shown = () => shownTypes(useDocument.getState().document, trackId).map((type) => type.name);
  expect(shown()).toEqual(["Lighting"]);
  act(() => useDocument.getState().undo());
  expect(shown()).toHaveLength(7);
  act(() => useDocument.getState().undo());
  expect(mode()).toBe("project");
});

test("in Show Mode the macOS menu items change nothing", async () => {
  const backend = new MemoryBackend();
  await openApp(sampleProject(["/music/a.wav"]), backend);
  const before = useDocument.getState().document;
  await act(() => setShowMode(true));
  act(() => backend.chooseMenuItem("togglePerTrackVisibility"));
  act(() => backend.chooseMenuItem("resetToUsedTypes"));
  expect(useDocument.getState().document).toBe(before);
});

test("the ⋯ items go the same way as the macOS menu", async () => {
  const app = await openApp(sampleProject(["/music/a.wav"]));
  const actions = await import("../shortcuts/actions");
  const run = vi.spyOn(actions, "runAction");
  await openMenu(app);
  await app.user.click(perTrack());
  await openMenu(app);
  await app.user.click(reset());
  // Copying needs the mode per track and a track selected.
  await openMenu(app);
  await app.user.click(perTrack());
  act(() =>
    useDocument.getState().selectTrack(useDocument.getState().document.tracks[0]?.id ?? null),
  );
  await openMenu(app);
  await app.user.click(copy());
  expect(run.mock.calls.map(([action]) => action)).toEqual([
    "togglePerTrackVisibility",
    "resetToUsedTypes",
    "togglePerTrackVisibility",
    "copyTypeVisibilityToAllTracks",
  ]);
  run.mockRestore();
});

test("over an open dialog the macOS menu items change nothing", async () => {
  const backend = new MemoryBackend();
  await openApp(sampleProject(["/music/a.wav"]), backend);
  const before = useDocument.getState().document;
  act(() => useUi.setState({ trackDialog: { kind: "new" } }));
  await screen.findByRole("dialog");
  act(() => backend.chooseMenuItem("togglePerTrackVisibility"));
  act(() => backend.chooseMenuItem("resetToUsedTypes"));
  expect(useDocument.getState().document).toBe(before);
  act(() => useUi.setState({ trackDialog: null }));
});

// Two tracks: the first hides Video, the second shows every type.
async function twoTracks(backend?: MemoryBackend) {
  const doc = sampleProject(["/music/a.wav", "/music/b.wav"]);
  const video = doc.cueTypes.find((type) => type.name === "Video")?.id ?? "";
  const [first, second] = doc.tracks;
  if (!first || !second) throw new Error("no tracks");
  const app = await openApp(
    { ...doc, tracks: [{ ...first, hiddenCueTypes: [video] }, second] },
    backend,
  );
  act(() => useDocument.getState().selectTrack(first.id));
  const names = (trackId: string) =>
    shownTypes(useDocument.getState().document, trackId).map((type) => type.name);
  return { app, first: first.id, second: second.id, names };
}

test("Copy Type Visibility to All Tracks hides on every track what the selected one hides", async () => {
  const { app, first, second, names } = await twoTracks();
  expect(names(second)).toContain("Video");
  await openMenu(app);
  await app.user.click(copy());
  expect(names(second)).toEqual(names(first));
  expect(names(second)).not.toContain("Video");
  act(() => useDocument.getState().undo());
  expect(names(second)).toContain("Video");
});

test("Copy Type Visibility to All Tracks is off project wide and with no track selected", async () => {
  const { app } = await twoTracks();
  act(() => useDocument.getState().selectTrack(null));
  await openMenu(app);
  expect((copy() as HTMLButtonElement).disabled).toBe(true);
  await app.user.keyboard("{Escape}");
  act(() =>
    useDocument.getState().selectTrack(useDocument.getState().document.tracks[0]?.id ?? null),
  );
  act(() => useDocument.getState().setCueTypeVisibility("project"));
  await openMenu(app);
  expect((copy() as HTMLButtonElement).disabled).toBe(true);
});

test("the macOS menu copies the selected track's visibility, and does nothing project wide", async () => {
  const backend = new MemoryBackend();
  const { first, second, names } = await twoTracks(backend);
  act(() => backend.chooseMenuItem("copyTypeVisibilityToAllTracks"));
  expect(names(second)).toEqual(names(first));
  act(() => useDocument.getState().undo());
  act(() => useDocument.getState().setCueTypeVisibility("project"));
  const before = useDocument.getState().document;
  act(() => backend.chooseMenuItem("copyTypeVisibilityToAllTracks"));
  expect(useDocument.getState().document).toBe(before);
});

test("Show Mode locks the copy, in the ⋯ menu and in the macOS menu", async () => {
  const backend = new MemoryBackend();
  const { app } = await twoTracks(backend);
  const before = useDocument.getState().document;
  await act(() => setShowMode(true));
  await openMenu(app);
  expect((copy() as HTMLButtonElement).disabled).toBe(true);
  act(() => backend.chooseMenuItem("copyTypeVisibilityToAllTracks"));
  expect(useDocument.getState().document).toBe(before);
});

test("over an open dialog the macOS copy changes nothing", async () => {
  const backend = new MemoryBackend();
  await twoTracks(backend);
  const before = useDocument.getState().document;
  act(() => useUi.setState({ trackDialog: { kind: "new" } }));
  await screen.findByRole("dialog");
  act(() => backend.chooseMenuItem("copyTypeVisibilityToAllTracks"));
  expect(useDocument.getState().document).toBe(before);
  act(() => useUi.setState({ trackDialog: null }));
});
