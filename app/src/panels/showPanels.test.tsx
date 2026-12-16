import { act, fireEvent, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { MemoryBackend } from "../backend/memory";
import { useDocument } from "../document/store";
import { useSession } from "../project/session";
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
  resetShowMode();
});

async function openShow() {
  const doc = sampleProject(["/m/a.wav", "/m/b.wav"]);
  doc.cues = [cueOf(doc, "a", 30), cueOf(doc, "b", 60)];
  const app = await openApp(doc);
  return app;
}

const store = () => useDocument.getState();

test("edit buttons are disabled in show mode", async () => {
  const { user } = await openShow();
  const tracks = within(screen.getByTestId("track-panel"));
  const newTrack = tracks.getByRole("button", { name: "New Track" });
  const editTrack = tracks.getByRole("button", { name: "Edit" });
  expect((newTrack as HTMLButtonElement).disabled).toBe(false);
  expect((editTrack as HTMLButtonElement).disabled).toBe(false);

  await act(() => setShowMode(true));
  expect((newTrack as HTMLButtonElement).disabled).toBe(true);
  expect((editTrack as HTMLButtonElement).disabled).toBe(true);

  await user.click(
    within(screen.getByTestId("cue-type-bar")).getByRole("button", { name: "Cue type menu" }),
  );
  for (const name of ["New Type", "Edit Cue Types…"]) {
    const item = screen.getByRole("menuitem", { name });
    expect((item as HTMLButtonElement).disabled).toBe(true);
  }
  await user.keyboard("{Escape}");

  await user.click(screen.getByRole("button", { name: "Project menu" }));
  expect(
    (screen.getByRole("menuitem", { name: "Import Cues…" }) as HTMLButtonElement).disabled,
  ).toBe(true);
  expect((screen.getByRole("menuitem", { name: "Save" }) as HTMLButtonElement).disabled).toBe(
    false,
  );
  expect(useUi.getState().trackDialog).toBeNull();
});

test("a track cannot be renamed or dragged in show mode, but it can be selected", async () => {
  const { user } = await openShow();
  await act(() => setShowMode(true));
  const rows = screen.getAllByRole("option");
  const first = rows[0] as HTMLElement;
  const second = rows[1] as HTMLElement;
  fireEvent.doubleClick(first);
  expect(screen.queryByRole("textbox", { name: "Track name" })).toBeNull();
  const before = store().history;
  fireEvent.pointerDown(first, { button: 0, clientY: 0 });
  fireEvent.pointerMove(window, { clientY: 60 });
  fireEvent.pointerUp(window);
  expect(store().history).toBe(before);
  await user.click(second);
  expect(store().selectedTrackId).toBe(store().document.tracks[1]?.id);
});

test("turning show mode on closes an open edit dialog", async () => {
  await openShow();
  act(() => useUi.setState({ trackDialog: { kind: "new" } }));
  expect(screen.getByRole("dialog")).toBeTruthy();
  await act(() => setShowMode(true));
  expect(useUi.getState().trackDialog).toBeNull();
});

test("a cue cell cannot be opened in show mode, and a click on a type drops no cue", async () => {
  const { user } = await openShow();
  await act(() => setShowMode(true));
  const cell = document.querySelector<HTMLElement>('[data-cue-id="a"] [data-cell="label"]');
  expect(cell).toBeTruthy();
  fireEvent.doubleClick(cell as HTMLElement);
  expect(document.querySelector('[data-cue-id="a"] input')).toBeNull();
  const cuesBefore = store().document.cues.length;
  const chip = document.querySelector<HTMLElement>(".cue-chip");
  await user.click(chip as HTMLElement);
  expect(store().document.cues).toHaveLength(cuesBefore);
});

async function openMissing() {
  const backend = new MemoryBackend();
  backend.markMediaMissing("/m/old.wav");
  const app = await openApp(sampleProject(["/m/old.wav"]), backend);
  return { ...app, backend };
}

test("the timeline's Locate File button is off in Show Mode", async () => {
  await openMissing();
  const button = () =>
    within(screen.getByTestId("timeline")).getByRole("button", { name: "Locate File…" });
  expect((button() as HTMLButtonElement).disabled).toBe(false);
  await act(() => setShowMode(true));
  expect((button() as HTMLButtonElement).disabled).toBe(true);
});

test("the relink dialog cannot locate a file in Show Mode", async () => {
  await openMissing();
  await act(() => setShowMode(true));
  const trackId = store().document.tracks[0]?.id ?? null;
  act(() => useUi.setState({ relinkTrackId: trackId }));
  const dialog = within(await screen.findByRole("dialog"));
  expect((dialog.getByRole("button", { name: "Locate File…" }) as HTMLButtonElement).disabled).toBe(
    true,
  );
  expect(dialog.getByText("Locked by Show Mode")).toBeTruthy();
  expect((dialog.getByRole("button", { name: "Cancel" }) as HTMLButtonElement).disabled).toBe(
    false,
  );
});

test("a file picked after Show Mode turned on changes nothing", async () => {
  const { user, backend } = await openMissing();
  let answer: (paths: string[]) => void = () => {};
  vi.spyOn(backend, "pickMediaFiles").mockReturnValue(
    new Promise<string[]>((resolve) => {
      answer = resolve;
    }),
  );
  await user.click(
    within(screen.getByTestId("timeline")).getByRole("button", { name: "Locate File…" }),
  );
  await user.click(
    within(await screen.findByRole("dialog")).getByRole("button", { name: "Locate File…" }),
  );
  const before = store().history;
  const trackId = store().document.tracks[0]?.id ?? null;
  await act(() => setShowMode(true));
  // Turning Show Mode on closes the dialog; open it again as the picker answers.
  act(() => useUi.setState({ relinkTrackId: trackId }));
  await act(async () => answer(["/m/old.wav"]));
  expect(store().history).toBe(before);
  expect(useSession.getState().unverifiedPaths).toEqual(["/m/old.wav"]);
  expect(useUi.getState().relinkTrackId).toBeNull();
});
