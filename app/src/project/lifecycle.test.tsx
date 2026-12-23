import { act, renderHook, screen, waitFor, within } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { MemoryBackend } from "../backend/memory";
import { type BackendErrorCode, DEFAULT_SETTINGS } from "../backend/port";
import { useDocument } from "../document/store";
import { useUi } from "../panels/ui";
import { useSettings } from "../settings/store";
import { setShowMode, useShowMode } from "../show/showMode";
import { sampleProject, startApp } from "../test/app";
import type { Lifecycle } from "./lifecycle";
import { useTrackMedia } from "./mediaCache";
import { useSession } from "./session";

const trackInput = { mediaPath: null, frameRate: "30", preRollSeconds: 0 } as const;

async function withRecents(paths: string[]) {
  const backend = new MemoryBackend();
  await backend.saveSettings({ ...DEFAULT_SETTINGS, recentProjects: paths });
  for (const path of paths) backend.seedProject(path, sampleProject());
  return backend;
}

async function chooseFromMenu(user: Awaited<ReturnType<typeof startApp>>["user"], item: string) {
  await user.click(screen.getByRole("button", { name: "Project menu" }));
  await user.click(screen.getByRole("menuitem", { name: item }));
}

function edit() {
  act(() => {
    useDocument.getState().addTrack(trackInput);
  });
}

test("the start screen lists recent projects and opens one on click", async () => {
  const backend = await withRecents(["/shows/tour/a.cuebo", "/shows/b.cuebo"]);
  const { user } = await startApp(backend);
  expect(backend.title).toBe("Cuebo");
  expect(screen.getByText("/shows/tour")).toBeTruthy();
  await user.click(screen.getByRole("button", { name: /b\.cuebo/ }));
  await screen.findByTestId("track-panel");
  expect(backend.title).toBe("b.cuebo — Cuebo");
  expect(useSession.getState().path).toBe("/shows/b.cuebo");
});

test("the start screen says so when there are no recent projects", async () => {
  await startApp();
  expect(screen.getByText("Projects you open or save will be listed here.")).toBeTruthy();
});

test("New Project shows an untitled document with seven cue types", async () => {
  const { user, backend } = await startApp();
  await user.click(screen.getByRole("button", { name: "New Project" }));
  await screen.findByTestId("track-panel");
  expect(useDocument.getState().document.cueTypes).toHaveLength(7);
  expect(useDocument.getState().document.tracks).toEqual([]);
  expect(backend.title).toBe("Untitled — Cuebo");
});

test("Save on an untitled project asks for a path once, then saves in place", async () => {
  const { user, backend } = await startApp();
  const pick = vi.spyOn(backend, "pickProjectSavePath");
  await user.click(screen.getByRole("button", { name: "New Project" }));
  edit();
  backend.queuePick("/shows/new.cuebo");
  await chooseFromMenu(user, "Save");
  await waitFor(() => expect(backend.title).toBe("new.cuebo — Cuebo"));
  expect((await backend.openProject("/shows/new.cuebo")).project.tracks).toHaveLength(1);

  edit();
  await chooseFromMenu(user, "Save");
  await waitFor(() => expect(useDocument.getState().dirty).toBe(false));
  expect((await backend.openProject("/shows/new.cuebo")).project.tracks).toHaveLength(2);
  expect(pick).toHaveBeenCalledTimes(1);
  expect(pick).toHaveBeenCalledWith("Untitled.cuebo");
});

test("a save path without the extension gets .cuebo", async () => {
  const { user, backend } = await startApp();
  await user.click(screen.getByRole("button", { name: "New Project" }));
  backend.queuePick("/shows/tour");
  await chooseFromMenu(user, "Save");
  await waitFor(() => expect(useSession.getState().path).toBe("/shows/tour.cuebo"));
});

test("a typed name that would replace another project goes back to the dialog first", async () => {
  const { user, backend } = await startApp();
  backend.seedProject("/shows/tour.cuebo", sampleProject([]));
  const pick = vi.spyOn(backend, "pickProjectSavePath");
  await user.click(screen.getByRole("button", { name: "New Project" }));
  edit();

  backend.queuePick("/shows/tour");
  await chooseFromMenu(user, "Save As…");
  await waitFor(() => expect(pick).toHaveBeenLastCalledWith("/shows/tour.cuebo"));
  expect(useSession.getState().path).toBeNull();
  expect(useSession.getState().notice).toBeNull();
  expect((await backend.openProject("/shows/tour.cuebo")).project.tracks).toHaveLength(0);

  backend.queuePick("/shows/tour");
  backend.queuePick("/shows/tour.cuebo");
  await chooseFromMenu(user, "Save As…");
  await waitFor(() => expect(useSession.getState().path).toBe("/shows/tour.cuebo"));
  expect((await backend.openProject("/shows/tour.cuebo")).project.tracks).toHaveLength(1);
});

test("cancelling the save dialog saves nothing and keeps the changes", async () => {
  const { user, backend } = await startApp();
  await user.click(screen.getByRole("button", { name: "New Project" }));
  edit();
  await chooseFromMenu(user, "Save");
  expect(useSession.getState().path).toBeNull();
  expect(useDocument.getState().dirty).toBe(true);
  expect(backend.title).toBe("• Untitled — Cuebo");
});

test("Save As moves the session to the new path and updates the title", async () => {
  const backend = await withRecents(["/shows/a.cuebo"]);
  const { user } = await startApp(backend);
  await user.click(screen.getByRole("button", { name: /a\.cuebo/ }));
  await screen.findByTestId("track-panel");
  edit();
  backend.queuePick("/shows/copy.cuebo");
  await chooseFromMenu(user, "Save As…");
  await waitFor(() => expect(backend.title).toBe("copy.cuebo — Cuebo"));
  expect(useSession.getState().path).toBe("/shows/copy.cuebo");
  expect((await backend.openProject("/shows/a.cuebo")).project.tracks).toHaveLength(0);
  expect((await backend.openProject("/shows/copy.cuebo")).project.tracks).toHaveLength(1);
});

test("the title shows a dot only while there are unsaved changes", async () => {
  const backend = await withRecents(["/shows/a.cuebo"]);
  const { user } = await startApp(backend);
  await user.click(screen.getByRole("button", { name: /a\.cuebo/ }));
  await screen.findByTestId("track-panel");
  expect(backend.title).toBe("a.cuebo — Cuebo");
  edit();
  expect(backend.title).toBe("• a.cuebo — Cuebo");
  act(() => useDocument.getState().undo());
  expect(backend.title).toBe("a.cuebo — Cuebo");
});

test("opening with unsaved changes asks first: Save, Don't Save, Cancel", async () => {
  const backend = await withRecents(["/shows/a.cuebo", "/shows/b.cuebo"]);
  const { user } = await startApp(backend);
  await user.click(screen.getByRole("button", { name: /a\.cuebo/ }));
  await screen.findByTestId("track-panel");

  edit();
  backend.queuePick("/shows/b.cuebo");
  await chooseFromMenu(user, "Open…");
  const dialog = await screen.findByRole("dialog");
  expect(dialog.textContent).toContain("a.cuebo");
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  expect(useSession.getState().path).toBe("/shows/a.cuebo");
  expect(useDocument.getState().document.tracks).toHaveLength(1);
  expect(screen.queryByRole("dialog")).toBeNull();

  await chooseFromMenu(user, "Open…");
  await user.click(await screen.findByRole("button", { name: "Save" }));
  await waitFor(() => expect(useSession.getState().path).toBe("/shows/b.cuebo"));
  expect((await backend.openProject("/shows/a.cuebo")).project.tracks).toHaveLength(1);

  edit();
  backend.queuePick("/shows/a.cuebo");
  await chooseFromMenu(user, "Open…");
  await user.click(await screen.findByRole("button", { name: "Don't Save" }));
  await waitFor(() => expect(useSession.getState().path).toBe("/shows/a.cuebo"));
  expect((await backend.openProject("/shows/b.cuebo")).project.tracks).toHaveLength(0);
  expect(useDocument.getState().dirty).toBe(false);
});

test("a file the system asks to open opens as Open… does, asking first about unsaved changes", async () => {
  const backend = await withRecents(["/shows/a.cuebo", "/shows/b.cuebo"]);
  const { user } = await startApp(backend);
  const pick = vi.spyOn(backend, "pickProjectToOpen");
  act(() => backend.requestOpen(["/shows/a.cuebo"]));
  await screen.findByTestId("track-panel");
  expect(useSession.getState().path).toBe("/shows/a.cuebo");

  edit();
  act(() => backend.requestOpen(["/shows/b.cuebo"]));
  await user.click(await screen.findByRole("button", { name: "Cancel" }));
  expect(useSession.getState().path).toBe("/shows/a.cuebo");
  expect(useDocument.getState().document.tracks).toHaveLength(1);

  act(() => backend.requestOpen(["/shows/b.cuebo"]));
  await user.click(await screen.findByRole("button", { name: "Don't Save" }));
  await waitFor(() => expect(useSession.getState().path).toBe("/shows/b.cuebo"));

  act(() => backend.requestOpen(["/shows/gone.cuebo"]));
  expect((await screen.findByRole("alert")).textContent).toContain("gone.cuebo");
  expect(useSession.getState().path).toBe("/shows/b.cuebo");
  expect(pick).not.toHaveBeenCalled();
});

test("a path with spaces and Vietnamese letters opens", async () => {
  const backend = await withRecents(["/shows/Đêm nhạc/mở màn.cuebo"]);
  await startApp(backend);
  act(() => backend.requestOpen(["/shows/Đêm nhạc/mở màn.cuebo"]));
  await screen.findByTestId("track-panel");
  expect(useSession.getState().path).toBe("/shows/Đêm nhạc/mở màn.cuebo");
  expect(backend.title).toBe("mở màn.cuebo — Cuebo");
});

test("of several files asked for at once, the first opens and the others are named as not", async () => {
  const backend = await withRecents(["/shows/a.cuebo", "/shows/b.cuebo", "/shows/c.cuebo"]);
  await startApp(backend);
  act(() => backend.requestOpen(["/shows/a.cuebo", "/shows/b.cuebo", "/shows/c.cuebo"]));
  expect((await screen.findByRole("status")).textContent).toContain(
    "2 other files were not opened",
  );
  expect(useSession.getState().path).toBe("/shows/a.cuebo");
});

test("a path that is not Unicode is named as not opened", async () => {
  const { backend } = await startApp();
  act(() => backend.requestOpen([], ["/shows/x\uFFFD.cuebo"]));
  expect((await screen.findByRole("status")).textContent).toContain("x\uFFFD.cuebo");
  expect(useSession.getState().screen).toBe("start");
});

test("a file asked for while another open waits for an answer is not opened", async () => {
  const backend = await withRecents(["/shows/a.cuebo", "/shows/b.cuebo", "/shows/c.cuebo"]);
  const { user } = await startApp(backend);
  const pick = vi.spyOn(backend, "pickProjectToOpen");
  await user.click(screen.getByRole("button", { name: /a\.cuebo/ }));
  await screen.findByTestId("track-panel");
  edit();
  backend.queuePick("/shows/c.cuebo");
  await chooseFromMenu(user, "Open…");
  await screen.findByRole("dialog");
  act(() => backend.requestOpen(["/shows/b.cuebo"]));
  expect((await screen.findByRole("status")).textContent).toContain("b.cuebo was not opened");
  await user.click(screen.getByRole("button", { name: "Don't Save" }));
  await waitFor(() => expect(useSession.getState().path).toBe("/shows/c.cuebo"));
  expect(pick).toHaveBeenCalledTimes(1);
  expect(screen.queryByRole("dialog")).toBeNull();
  // The open that went through does not wipe the notice of the one that did not.
  expect((await screen.findByRole("status")).textContent).toContain("b.cuebo was not opened");
});

test("a file asked for while the changed-file question is open is not opened", async () => {
  const backend = await withRecents(["/shows/a.cuebo"]);
  backend.seedProject("/shows/b.cuebo", sampleProject(["/m/x.wav", "/m/y.wav", "/m/z.wav"]));
  const { user } = await startApp(backend);
  await user.click(screen.getByRole("button", { name: /a\.cuebo/ }));
  await screen.findByTestId("track-panel");
  backend.seedProject("/shows/a.cuebo", sampleProject(["/m/x.wav"]));
  await chooseFromMenu(user, "Save");
  const dialog = await screen.findByRole("dialog", { name: "a.cuebo was changed outside Cuebo" });
  act(() => backend.requestOpen(["/shows/b.cuebo"]));
  await user.click(within(dialog).getByRole("button", { name: "Overwrite" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(useSession.getState().path).toBe("/shows/a.cuebo");
  expect(await tracksIn(backend, "/shows/a.cuebo")).toBe(0);
  expect((await screen.findByRole("status")).textContent).toContain("b.cuebo was not opened");
});

test("opening closes the dialogs of the project before", async () => {
  const backend = await withRecents(["/shows/a.cuebo", "/shows/b.cuebo"]);
  await startApp(backend);
  act(() => backend.requestOpen(["/shows/a.cuebo"]));
  await screen.findByTestId("track-panel");
  act(() => useUi.setState({ importOpen: true, ltcAsk: { paths: ["/m/x.wav"] } }));
  act(() => backend.requestOpen(["/shows/b.cuebo"]));
  await waitFor(() => expect(useSession.getState().path).toBe("/shows/b.cuebo"));
  expect(useUi.getState().importOpen).toBe(false);
  expect(useUi.getState().ltcAsk).toBeNull();
});

test("in Show Mode a file from the system asks before it replaces the show", async () => {
  const backend = await withRecents(["/shows/a.cuebo", "/shows/b.cuebo"]);
  const { user } = await startApp(backend);
  act(() => backend.requestOpen(["/shows/a.cuebo"]));
  await screen.findByTestId("track-panel");
  edit();
  await act(() => setShowMode(true));
  act(() => backend.requestOpen(["/shows/b.cuebo"]));
  expect(await screen.findByText("Open another project in Show Mode?")).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  expect(useSession.getState().path).toBe("/shows/a.cuebo");

  expect(useShowMode.getState().on).toBe(true);

  act(() => backend.requestOpen(["/shows/b.cuebo"]));
  await user.click(await screen.findByRole("button", { name: "Open" }));
  // The unsaved question comes next.
  await user.click(await screen.findByRole("button", { name: "Don't Save" }));
  await waitFor(() => expect(useSession.getState().path).toBe("/shows/b.cuebo"));
});

test("closing the window with unsaved changes is held until answered", async () => {
  const { user, backend } = await startApp();
  expect(await backend.requestClose()).toBe(true);

  await user.click(screen.getByRole("button", { name: "New Project" }));
  expect(await backend.requestClose()).toBe(true);

  edit();
  let closing = backend.requestClose();
  await user.click(await screen.findByRole("button", { name: "Cancel" }));
  expect(await closing).toBe(false);

  closing = backend.requestClose();
  await user.click(await screen.findByRole("button", { name: "Don't Save" }));
  expect(await closing).toBe(true);

  backend.queuePick("/shows/kept.cuebo");
  closing = backend.requestClose();
  await user.click(await screen.findByRole("button", { name: "Save" }));
  expect(await closing).toBe(true);
  expect((await backend.openProject("/shows/kept.cuebo")).project.tracks).toHaveLength(1);
});

test("answering Save but cancelling the file dialog does not close", async () => {
  const { user, backend } = await startApp();
  await user.click(screen.getByRole("button", { name: "New Project" }));
  edit();
  const closing = backend.requestClose();
  await user.click(await screen.findByRole("button", { name: "Save" }));
  expect(await closing).toBe(false);
  expect(useDocument.getState().dirty).toBe(true);
});

test("Escape in the unsaved dialog means Cancel", async () => {
  const { user, backend } = await startApp();
  await user.click(screen.getByRole("button", { name: "New Project" }));
  edit();
  const closing = backend.requestClose();
  await screen.findByRole("dialog");
  await user.keyboard("{Escape}");
  expect(await closing).toBe(false);
});

test("a save that fails keeps the document dirty and shows the error", async () => {
  const backend = await withRecents(["/shows/a.cuebo"]);
  const { user } = await startApp(backend);
  await user.click(screen.getByRole("button", { name: /a\.cuebo/ }));
  await screen.findByTestId("track-panel");
  edit();
  backend.failNextSave({ code: "io", message: "No space left on device" });
  await chooseFromMenu(user, "Save");
  const alert = await screen.findByRole("alert");
  expect(alert.textContent).toContain("Could not save a.cuebo");
  expect(alert.textContent).toContain("No space left on device");
  expect(useDocument.getState().dirty).toBe(true);
  expect((await backend.openProject("/shows/a.cuebo")).project.tracks).toHaveLength(0);

  await user.click(screen.getByRole("button", { name: "Dismiss" }));
  expect(screen.queryByRole("alert")).toBeNull();
});

async function saveOverChangedFile() {
  const backend = await withRecents(["/shows/a.cuebo"]);
  const app = await startApp(backend);
  await app.user.click(screen.getByRole("button", { name: /a\.cuebo/ }));
  await screen.findByTestId("track-panel");
  edit();
  // Another machine saves the same file meanwhile.
  backend.seedProject("/shows/a.cuebo", sampleProject(["/m/x.wav", "/m/y.wav"]));
  await chooseFromMenu(app.user, "Save");
  const dialog = await screen.findByRole("dialog", { name: "a.cuebo was changed outside Cuebo" });
  expect(dialog.textContent).toContain(
    "The file was changed outside Cuebo since it was last opened or saved.",
  );
  const press = (name: string) => app.user.click(within(dialog).getByRole("button", { name }));
  return { ...app, press };
}

const tracksIn = async (backend: MemoryBackend, path: string) =>
  (await backend.openProject(path)).project.tracks.length;

test("saving over a file changed outside Cuebo asks first; Cancel keeps the changes", async () => {
  const { backend, press } = await saveOverChangedFile();
  await press("Cancel");
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(useDocument.getState().dirty).toBe(true);
  expect(await tracksIn(backend, "/shows/a.cuebo")).toBe(2);
});

test("Overwrite saves over the changed file and takes its new stamp", async () => {
  const { backend, user, press } = await saveOverChangedFile();
  await press("Overwrite");
  await waitFor(() => expect(useDocument.getState().dirty).toBe(false));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(await tracksIn(backend, "/shows/a.cuebo")).toBe(1);

  edit();
  await chooseFromMenu(user, "Save");
  await waitFor(() => expect(useDocument.getState().dirty).toBe(false));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(await tracksIn(backend, "/shows/a.cuebo")).toBe(2);
});

test("Save As… from the changed-file question saves elsewhere and leaves that file alone", async () => {
  const { backend, press } = await saveOverChangedFile();
  backend.queuePick("/shows/copy.cuebo");
  await press("Save As…");
  await waitFor(() => expect(useSession.getState().path).toBe("/shows/copy.cuebo"));
  expect(useDocument.getState().dirty).toBe(false);
  expect(await tracksIn(backend, "/shows/copy.cuebo")).toBe(1);
  expect(await tracksIn(backend, "/shows/a.cuebo")).toBe(2);
});

test("a second save while the changed-file question is open is cancelled at once", async () => {
  const { backend, services, press } = await saveOverChangedFile();
  let second: Promise<boolean> | undefined;
  act(() => {
    second = services.lifecycle.save();
  });
  const pending = new Promise((resolve) => setTimeout(() => resolve("pending"), 200));
  expect(await Promise.race([second, pending])).toBe(false);
  expect(screen.getByRole("dialog")).toBeTruthy();
  await press("Overwrite");
  await waitFor(() => expect(useDocument.getState().dirty).toBe(false));
  expect(useSession.getState().changed).toBeNull();
  expect(await tracksIn(backend, "/shows/a.cuebo")).toBe(1);
});

test("after Save As, saving the new file asks nothing: its stamp is fresh", async () => {
  const backend = await withRecents(["/shows/a.cuebo"]);
  const { user } = await startApp(backend);
  await user.click(screen.getByRole("button", { name: /a\.cuebo/ }));
  await screen.findByTestId("track-panel");
  edit();
  backend.queuePick("/shows/copy.cuebo");
  await chooseFromMenu(user, "Save As…");
  await waitFor(() => expect(useSession.getState().path).toBe("/shows/copy.cuebo"));
  expect(useSession.getState().stamp).toBe((await backend.openProject("/shows/copy.cuebo")).stamp);

  edit();
  await chooseFromMenu(user, "Save");
  await waitFor(() => expect(useDocument.getState().dirty).toBe(false));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(await tracksIn(backend, "/shows/copy.cuebo")).toBe(2);
});

test("opening another file takes that file's stamp", async () => {
  const backend = await withRecents(["/shows/a.cuebo", "/shows/b.cuebo"]);
  const { services } = await startApp(backend);
  await act(() => services.lifecycle.openProject("/shows/a.cuebo"));
  const a = useSession.getState().stamp;
  await act(() => services.lifecycle.openProject("/shows/b.cuebo"));
  const b = (await backend.openProject("/shows/b.cuebo")).stamp;
  expect(b).not.toBeNull();
  expect(useSession.getState().stamp).toBe(b);
  expect(b).not.toBe(a);
});

test("a new project, the start screen and an opened backup have no stamp to check", async () => {
  const backend = await withRecents(["/shows/a.cuebo"]);
  const backup = "/Backups/a 2026-12-15 21.30.05.cuebo";
  backend.seedProject(backup, sampleProject(), "a");
  const { services } = await startApp(backend);
  const save = vi.spyOn(backend, "saveProject");
  const opened = () => act(() => services.lifecycle.openProject("/shows/a.cuebo"));

  await opened();
  await act(() => services.lifecycle.newProject());
  expect(useSession.getState().stamp).toBeNull();
  backend.queuePick("/shows/a.cuebo");
  await act(() => services.lifecycle.save());
  expect(save.mock.lastCall?.[3]).toBeUndefined();

  await opened();
  await act(() => services.lifecycle.closeToStart());
  expect(useSession.getState().stamp).toBeNull();

  await opened();
  await act(() => services.lifecycle.openProject(backup));
  expect(useSession.getState().stamp).toBeNull();
  backend.queuePick("/shows/a.cuebo");
  await act(() => services.lifecycle.save());
  expect(save.mock.lastCall?.[3]).toBeUndefined();
});

test.each<[BackendErrorCode, string]>([
  ["notAProject", "This is not a Cuebo project file."],
  ["newerVersion", "This project was made by a newer version of Cuebo. Update Cuebo to open it."],
  ["invalid", "This project file is damaged."],
  ["io", "The file could not be read or written."],
])("opening a %s file shows its message and keeps the current project", async (code, message) => {
  const backend = await withRecents(["/shows/a.cuebo"]);
  backend.seedProjectError("/shows/bad.cuebo", { code, message: "detail-from-backend" });
  const { user } = await startApp(backend);
  await user.click(screen.getByRole("button", { name: /a\.cuebo/ }));
  await screen.findByTestId("track-panel");
  backend.queuePick("/shows/bad.cuebo");
  await chooseFromMenu(user, "Open…");
  const alert = await screen.findByRole("alert");
  expect(alert.textContent).toContain("Could not open bad.cuebo");
  expect(alert.textContent).toContain(message);
  if (code === "invalid" || code === "io")
    expect(alert.textContent).toContain("detail-from-backend");
  else expect(alert.textContent).not.toContain("detail-from-backend");
  expect(useSession.getState().path).toBe("/shows/a.cuebo");
  expect(useSettings.getState().settings.recentProjects).toEqual(["/shows/a.cuebo"]);
});

/** Saves /shows/a.cuebo, or as `copy`, holding the write until `change` has replaced the document. */
async function saveFinishingAfter(
  change: (lifecycle: Lifecycle) => Promise<boolean>,
  copy?: string,
) {
  const backend = new MemoryBackend();
  backend.seedProject("/shows/a.cuebo", sampleProject([null]));
  backend.seedProject("/shows/b.cuebo", sampleProject([null, null]));
  const { services } = await startApp(backend);
  await act(() => services.lifecycle.openProject("/shows/a.cuebo"));
  const write = backend.saveProject.bind(backend);
  let finish = () => {};
  vi.spyOn(backend, "saveProject").mockImplementationOnce(
    (...args) => new Promise((resolve) => (finish = () => resolve(write(...args)))),
  );
  if (copy) backend.queuePick(copy);
  const saved = copy ? services.lifecycle.saveAs() : services.lifecycle.save();
  await act(() => change(services.lifecycle));
  if (useSession.getState().screen === "project") edit();
  await act(async () => {
    finish();
    await saved;
  });
  return { backend, services };
}

test("a save that ends after another project opened leaves that project where it was", async () => {
  const { backend, services } = await saveFinishingAfter((lifecycle) =>
    lifecycle.openProject("/shows/b.cuebo"),
  );
  expect(useSession.getState().path).toBe("/shows/b.cuebo");
  expect(useDocument.getState().dirty).toBe(true);
  expect(useSettings.getState().settings.recentProjects[0]).toBe("/shows/b.cuebo");

  await act(() => services.lifecycle.save());
  expect((await backend.openProject("/shows/a.cuebo")).project.tracks).toHaveLength(1);
  expect((await backend.openProject("/shows/b.cuebo")).project.tracks).toHaveLength(3);
});

test.each<[string, (lifecycle: Lifecycle) => Promise<boolean>]>([
  ["a new project", (lifecycle) => lifecycle.newProject()],
  ["the start screen", (lifecycle) => lifecycle.closeToStart()],
])("a save that ends after %s took its place gives it no path", async (_, change) => {
  await saveFinishingAfter(change);
  expect(useSession.getState().path).toBeNull();
});

test("a Save As that ends after another project opened is still a recent project", async () => {
  const { backend } = await saveFinishingAfter(
    (lifecycle) => lifecycle.openProject("/shows/b.cuebo"),
    "/shows/copy.cuebo",
  );
  expect((await backend.loadSettings()).recentProjects).toEqual([
    "/shows/b.cuebo",
    "/shows/copy.cuebo",
    "/shows/a.cuebo",
  ]);
  expect(useSession.getState().path).toBe("/shows/b.cuebo");
  expect(useDocument.getState().dirty).toBe(true);
  expect(backend.title).toBe("• b.cuebo — Cuebo");
});

test("a Save As that ends after a new project took its place is a recent project", async () => {
  const { backend } = await saveFinishingAfter(
    (lifecycle) => lifecycle.newProject(),
    "/shows/copy.cuebo",
  );
  expect((await backend.loadSettings()).recentProjects).toEqual([
    "/shows/copy.cuebo",
    "/shows/a.cuebo",
  ]);
  expect(useSession.getState().path).toBeNull();
  expect(backend.title).toBe("• Untitled — Cuebo");
});

test("a recent project that no longer exists can be removed from the list", async () => {
  const backend = new MemoryBackend();
  backend.seedProject("/shows/here.cuebo", sampleProject());
  await backend.saveSettings({
    ...DEFAULT_SETTINGS,
    recentProjects: ["/shows/gone.cuebo", "/shows/here.cuebo"],
  });
  const { user } = await startApp(backend);
  await user.click(screen.getByRole("button", { name: /gone\.cuebo/ }));
  await user.click(await screen.findByRole("button", { name: "Remove from list" }));
  expect(screen.queryByRole("button", { name: /gone\.cuebo/ })).toBeNull();
  expect(screen.queryByRole("alert")).toBeNull();
  expect((await backend.loadSettings()).recentProjects).toEqual(["/shows/here.cuebo"]);
});

test("recent projects keep the latest ten, most recent first, without duplicates", async () => {
  const paths = Array.from({ length: 12 }, (_, i) => `/shows/p${i}.cuebo`);
  const backend = new MemoryBackend();
  for (const path of paths) backend.seedProject(path, sampleProject());
  const { services } = await startApp(backend);
  for (const path of paths) await act(() => services.lifecycle.openProject(path));
  await act(() => services.lifecycle.openProject("/shows/p5.cuebo"));
  const recents = (await backend.loadSettings()).recentProjects;
  expect(recents).toHaveLength(10);
  expect(recents[0]).toBe("/shows/p5.cuebo");
  expect(recents[1]).toBe("/shows/p11.cuebo");
  expect(new Set(recents).size).toBe(10);
});

test("Close Project returns to the start screen", async () => {
  const backend = await withRecents(["/shows/a.cuebo"]);
  const { user } = await startApp(backend);
  await user.click(screen.getByRole("button", { name: /a\.cuebo/ }));
  await screen.findByTestId("track-panel");
  await chooseFromMenu(user, "Close Project");
  await screen.findByRole("button", { name: "New Project" });
  expect(backend.title).toBe("Cuebo");
  expect(useSession.getState().path).toBeNull();
});

test("tracks whose media did not resolve are reported as missing", async () => {
  const backend = new MemoryBackend();
  backend.seedProject("/shows/a.cuebo", sampleProject(["/music/one.wav", "/music/two.wav", null]));
  backend.markMediaMissing("/music/two.wav");
  const { services } = await startApp(backend);
  await act(() => services.lifecycle.openProject("/shows/a.cuebo"));
  const [one, two, three] = useDocument.getState().document.tracks;
  expect(useSession.getState().unverifiedPaths).toEqual(["/music/two.wav"]);

  const states = renderHook(() => [
    useTrackMedia(one?.id ?? null),
    useTrackMedia(two?.id ?? null),
    useTrackMedia(three?.id ?? null),
    useTrackMedia(null),
  ]);
  await waitFor(() => expect(states.result.current[0]?.status).toBe("ready"));
  expect(states.result.current.map((s) => s.status)).toEqual(["ready", "missing", "none", "none"]);
});

test("media analysis runs once per file and is reused", async () => {
  const backend = new MemoryBackend();
  backend.seedProject("/shows/a.cuebo", sampleProject(["/music/one.wav", "/music/one.wav"]));
  const analyze = vi.spyOn(backend, "analyzeMedia");
  const { services } = await startApp(backend);
  await act(() => services.lifecycle.openProject("/shows/a.cuebo"));
  const [a, b] = useDocument.getState().document.tracks;
  const first = renderHook(() => useTrackMedia(a?.id ?? null));
  const second = renderHook(() => useTrackMedia(b?.id ?? null));
  await waitFor(() => expect(second.result.current.status).toBe("ready"));
  first.rerender();
  expect(first.result.current.status).toBe("ready");
  expect(analyze).toHaveBeenCalledTimes(1);
});

test("media that fails to decode reports the error; a vanished file counts as missing", async () => {
  const backend = new MemoryBackend();
  backend.seedProject("/shows/a.cuebo", sampleProject(["/music/bad.wav", "/music/gone.wav"]));
  backend.seedMedia("/music/bad.wav", { code: "unsupportedMedia", message: "not audio" });
  backend.seedMedia("/music/gone.wav", { code: "io", message: "No such file" });
  const { services } = await startApp(backend);
  await act(() => services.lifecycle.openProject("/shows/a.cuebo"));
  const [bad, gone] = useDocument.getState().document.tracks;
  const states = renderHook(() => [
    useTrackMedia(bad?.id ?? null),
    useTrackMedia(gone?.id ?? null),
  ]);
  await waitFor(() => expect(states.result.current[1]?.status).toBe("missing"));
  expect(states.result.current[0]).toMatchObject({
    status: "error",
    error: { code: "unsupportedMedia" },
  });
});

test("a backup opens as an unsaved copy named after its project", async () => {
  const backend = new MemoryBackend();
  const path = "/Backups/Tour 2026-12-15 21.30.05.cuebo";
  backend.seedProject(path, sampleProject(["/m/a.wav"]), "Tour");
  const { services } = await startApp(backend);
  await act(() => services.lifecycle.openProject(path));
  expect(useSession.getState()).toMatchObject({ screen: "project", path: null, backupOf: "Tour" });
  expect(useDocument.getState().dirty).toBe(true);
  expect(useDocument.getState().document.tracks).toHaveLength(1);
  // What was opened counts as backed up, until it is edited.
  expect(useSession.getState().backupBase).toBe(useDocument.getState().document);
  await waitFor(() => expect(backend.title).toBe("• Tour — Cuebo"));
  expect(useSettings.getState().settings.recentProjects).not.toContain(path);
  expect((await backend.loadSettings()).recentProjects).not.toContain(path);
});

test("saving an opened backup asks where to save, suggesting the name of its project", async () => {
  const backend = new MemoryBackend();
  const path = "/Backups/Tour 2026-12-15 21.30.05.cuebo";
  backend.seedProject(path, sampleProject(), "Tour");
  const { services } = await startApp(backend);
  await act(() => services.lifecycle.openProject(path));
  const pick = vi.spyOn(backend, "pickProjectSavePath");
  backend.queuePick("/shows/Tour.cuebo");
  await act(() => services.lifecycle.save());
  expect(pick).toHaveBeenCalledWith("Tour.cuebo");
  expect(useSession.getState()).toMatchObject({
    path: "/shows/Tour.cuebo",
    backupOf: null,
    backupBase: null,
  });
  expect(useDocument.getState().dirty).toBe(false);
  await waitFor(() => expect(backend.title).toBe("Tour.cuebo — Cuebo"));
});

test("opening another project or starting a new one forgets the backup it came from", async () => {
  const backend = new MemoryBackend();
  const path = "/Backups/Tour 2026-12-15 21.30.05.cuebo";
  backend.seedProject(path, sampleProject(), "Tour");
  backend.seedProject("/shows/b.cuebo", sampleProject());
  const { services } = await startApp(backend);
  await act(() => services.lifecycle.openProject(path));
  expect(useSession.getState()).toMatchObject({ backupOf: "Tour", backupFile: path });
  act(() => useDocument.getState().markSaved());
  await act(() => services.lifecycle.openProject("/shows/b.cuebo"));
  expect(useSession.getState()).toMatchObject({ path: "/shows/b.cuebo", backupOf: null });
  await act(() => services.lifecycle.openProject(path));
  act(() => useDocument.getState().markSaved());
  await act(() => services.lifecycle.closeToStart());
  expect(useSession.getState().backupOf).toBeNull();
});

function pretendPlaying(services: Awaited<ReturnType<typeof startApp>>["services"]) {
  const state = services.transport.getState();
  vi.spyOn(services.transport, "getState").mockReturnValue({ ...state, status: "playing" });
}

test("asks before quitting while playing in show mode, and before the unsaved question", async () => {
  const { user, backend, services } = await startApp();
  await user.click(screen.getByRole("button", { name: "New Project" }));
  edit();
  await act(() => setShowMode(true));
  pretendPlaying(services);
  let closing = backend.requestClose();
  await user.click(await screen.findByRole("button", { name: "Cancel" }));
  expect(await closing).toBe(false);
  expect(screen.queryByText("Save changes to Untitled?")).toBeNull();

  closing = backend.requestClose();
  expect(await screen.findByText("Quit while playing?")).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Quit" }));
  // The unsaved question comes next.
  await user.click(await screen.findByRole("button", { name: "Don't Save" }));
  expect(await closing).toBe(true);
  expect(useShowMode.getState().on).toBe(true);
});

test("quitting does not ask when show mode is off or nothing is playing", async () => {
  const { user, backend, services } = await startApp();
  await user.click(screen.getByRole("button", { name: "New Project" }));
  pretendPlaying(services);
  expect(await backend.requestClose()).toBe(true);
  vi.restoreAllMocks();
  await act(() => setShowMode(true));
  expect(await backend.requestClose()).toBe(true);
});

test("dropped files are ignored in show mode", async () => {
  const { user, backend } = await startApp();
  await user.click(screen.getByRole("button", { name: "New Project" }));
  act(() => backend.dropFiles(["/music/a.wav"]));
  await user.click(await screen.findByRole("button", { name: "No LTC" }));
  expect(useDocument.getState().document.tracks).toHaveLength(1);
  await act(() => setShowMode(true));
  act(() => backend.dropFiles(["/music/b.wav", "/music/c.wav"]));
  expect(screen.queryByRole("button", { name: "No LTC" })).toBeNull();
  expect(useDocument.getState().document.tracks).toHaveLength(1);
  expect(useSession.getState().notice).toBeNull();
});
