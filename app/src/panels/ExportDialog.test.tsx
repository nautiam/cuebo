import { act, screen, waitFor, within } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { MemoryBackend } from "../backend/memory";
import type { Table } from "../backend/port";
import { toggleSolo } from "../cues/session";
import { useDocument } from "../document/store";
import { CHAMSYS_HEADER } from "../exchange/chamsys";
import { eosMessages } from "../exchange/eos";
import { EXPORT_HEADER } from "../exchange/exportRows";
import { REAPER_HEADER } from "../exchange/reaper";
import { useSession } from "../project/session";
import { useSettings } from "../settings/store";
import { openApp, sampleProject, startApp } from "../test/app";
import { cueOf } from "../test/cues";
import { useUi } from "./ui";

// What the Eos builder gives when a test sets it; by default it builds as it does in the app.
const builtEos = vi.hoisted(() => ({
  next: null as null | { messages: []; warnings: string[] },
}));
vi.mock("../exchange/eos", async (importOriginal) => {
  const real = await importOriginal<typeof import("../exchange/eos")>();
  return {
    ...real,
    eosMessages: (...args: Parameters<typeof real.eosMessages>) =>
      builtEos.next ?? real.eosMessages(...args),
  };
});

// Four tracks; the fourth has no cue. The project is /shows/a.cuebo, so files start with "a".
function project() {
  const base = sampleProject(["/m/0.wav", "/m/1.wav", "/m/2.wav", "/m/3.wav"]);
  const tracks = base.tracks.map((track, i) => ({ ...track, name: `T${i + 1}` }));
  const doc = { ...base, tracks };
  const cues = [
    cueOf(doc, "a", 30, 0, { label: "one" }, 0),
    cueOf(doc, "b", 60, 1, { label: "two" }, 0),
    cueOf(doc, "c", 30, 0, { label: "three" }, 1),
    cueOf(doc, "d", 90, 0, { label: "four" }, 2),
  ];
  // Video is hidden on every track.
  const video = doc.cueTypes[2]?.id ?? "";
  const hidden = doc.tracks.map((track) => ({ ...track, hiddenCueTypes: [video] }));
  return { ...doc, tracks: hidden, cues };
}

async function open(backend = new MemoryBackend(), doc = project()) {
  return openApp(doc, backend);
}

type App = Awaited<ReturnType<typeof open>>;

async function start(app: App, how: "keys" | "menu" = "keys") {
  if (how === "keys") await app.user.keyboard("{Control>}{Shift>}e{/Shift}{/Control}");
  else {
    await app.user.click(screen.getByRole("button", { name: "Project menu" }));
    await app.user.click(screen.getByRole("menuitem", { name: "Export Cues…" }));
  }
  return within(await screen.findByRole("dialog", { name: "Export Cues" }));
}

const box = (dialog: ReturnType<typeof within>, name: string) =>
  dialog.getByRole("checkbox", { name }) as HTMLInputElement;
const exportButton = (dialog: ReturnType<typeof within>) =>
  dialog.getByRole("button", { name: "Export" }) as HTMLButtonElement;
const notice = () => (screen.getByRole("status").textContent ?? "").replace(/Dismiss$/, "");

test("Mod+Shift+E and the menu item open the dialog", async () => {
  const app = await open();
  const first = await start(app, "keys");
  await app.user.click(first.getByRole("button", { name: "Cancel" }));
  expect(screen.queryByRole("dialog")).toBeNull();
  await start(app, "menu");
  expect(useUi.getState().exportOpen).toBe(true);
});

test("File › Export Cues… in the macOS menu opens the dialog, but not over another", async () => {
  const app = await open();
  act(() => app.backend.chooseMenuItem("exportCues"));
  const dialog = within(await screen.findByRole("dialog", { name: "Export Cues" }));
  act(() => app.backend.chooseMenuItem("importCues"));
  expect(screen.getAllByRole("dialog")).toHaveLength(1);
  await app.user.click(dialog.getByRole("button", { name: "Cancel" }));
  expect(useUi.getState().exportOpen).toBe(false);
});

test("a project without cues says so and opens nothing", async () => {
  const app = await open(new MemoryBackend(), { ...project(), cues: [] });
  await app.user.keyboard("{Control>}{Shift>}e{/Shift}{/Control}");
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(useSession.getState().notice).toMatchObject({ kind: "info", key: "export.noCues" });
  expect(notice()).toContain("no cues to export");
});

test("it needs no selected track", async () => {
  const doc = { ...project(), tracks: [], cues: [] };
  const app = await open(new MemoryBackend(), doc);
  await app.user.keyboard("{Control>}{Shift>}e{/Shift}{/Control}");
  expect(useSession.getState().notice).toMatchObject({ key: "export.noCues" });
});

test("every shown type and every track is ticked at first; Select All ticks the rest", async () => {
  const app = await open();
  const dialog = await start(app);
  expect(box(dialog, "Lighting").checked).toBe(true);
  expect(box(dialog, "Sound").checked).toBe(true);
  // The third type is hidden: listed, not ticked.
  expect(box(dialog, "Video (hidden)").checked).toBe(false);
  for (const name of ["T1", "T2", "T3", "T4"]) expect(box(dialog, name).checked).toBe(true);
  await app.user.click(box(dialog, "T2"));
  await app.user.click(box(dialog, "T4"));
  expect([box(dialog, "T2").checked, box(dialog, "T4").checked]).toEqual([false, false]);
  await app.user.click(dialog.getByRole("button", { name: "Select All" }));
  for (const name of ["T1", "T2", "T3", "T4"]) expect(box(dialog, name).checked).toBe(true);
});

test("a type left out of solo is listed and not ticked", async () => {
  const doc = project();
  const app = await open(new MemoryBackend(), doc);
  act(() => toggleSolo(doc.cueTypes[1]?.id ?? ""));
  const dialog = await start(app);
  expect(box(dialog, "Lighting").checked).toBe(false);
  expect(box(dialog, "Sound").checked).toBe(true);
});

test("a locked type is ticked: exporting only reads", async () => {
  const app = await open();
  act(() => {
    const store = useDocument.getState();
    store.setCueTypeLocked(store.document.cueTypes[0]?.id ?? "", true);
  });
  const dialog = await start(app);
  expect(box(dialog, "Lighting").checked).toBe(true);
});

test("the dialog says how many cues and files will be written", async () => {
  const app = await open();
  const dialog = await start(app);
  expect(dialog.getByRole("status").textContent).toBe("4 cues will be written to 1 file.");
  await app.user.click(box(dialog, "Sound"));
  expect(dialog.getByRole("status").textContent).toBe("3 cues will be written to 1 file.");
  await app.user.click(dialog.getByRole("checkbox", { name: "One file for each track" }));
  expect(dialog.getByRole("status").textContent).toBe("3 cues will be written to 3 files.");
});

test("one file goes through the save dialog", async () => {
  const backend = new MemoryBackend();
  const write = vi.spyOn(backend, "writeTable");
  const pick = vi.spyOn(backend, "pickTableSavePath");
  const app = await open(backend);
  const dialog = await start(app);
  backend.queuePick("/out/show.csv");
  await app.user.click(exportButton(dialog));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(pick).toHaveBeenCalledWith("/shows/a.csv", "csv");
  const table = backend.writtenTable("/out/show.csv") as Table;
  expect(table.delimiter).toBe("comma");
  expect(table.rows[0]).toEqual([...EXPORT_HEADER]);
  expect(table.rows.slice(1).map((row) => row[4])).toEqual(["one", "two", "three", "four"]);
  expect(write).toHaveBeenCalledWith("/out/show.csv", expect.anything(), "replace");
  expect(notice()).toBe("Exported 4 cues to show.csv.");
});

test("a TAB file is suggested with the .tsv name and written with tabs", async () => {
  const backend = new MemoryBackend();
  const pick = vi.spyOn(backend, "pickTableSavePath");
  const app = await open(backend);
  const dialog = await start(app);
  await app.user.click(dialog.getByRole("radio", { name: /TAB/ }));
  backend.queuePick("/out/show.tsv");
  await app.user.click(exportButton(dialog));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(pick).toHaveBeenCalledWith("/shows/a.tsv", "tab");
  expect(backend.writtenTable("/out/show.tsv")?.delimiter).toBe("tab");
});

test("Reaper markers go to a CSV file in Reaper's layout, timed from the start of the track", async () => {
  const backend = new MemoryBackend();
  const pick = vi.spyOn(backend, "pickTableSavePath");
  const app = await open(backend);
  const dialog = await start(app);
  await app.user.click(dialog.getByRole("radio", { name: "Reaper markers (CSV)" }));
  expect(dialog.getByText(/place the music at the start of the REAPER project/)).toBeTruthy();
  backend.queuePick("/out/show");
  await app.user.click(exportButton(dialog));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(pick).toHaveBeenCalledWith("/shows/a - Reaper.csv", "csv");
  const table = backend.writtenTable("/out/show.csv") as Table;
  expect(table.delimiter).toBe("comma");
  expect(table.rows[0]).toEqual([...REAPER_HEADER]);
  expect(table.rows.slice(1).map((row) => row.slice(0, 3))).toEqual([
    ["M1", "one", "0:01.000"],
    ["M2", "three", "0:01.000"],
    ["M3", "two", "0:02.000"],
    ["M4", "four", "0:03.000"],
  ]);
  expect(notice()).toBe("Exported 4 cues to show.csv.");
});

test("a name typed without an extension gets .csv or .tsv and is written with create", async () => {
  const backend = new MemoryBackend();
  const write = vi.spyOn(backend, "writeTable");
  const app = await open(backend);
  const dialog = await start(app);
  backend.queuePick("/out/show");
  await app.user.click(exportButton(dialog));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(backend.writtenTable("/out/show")).toBeUndefined();
  expect(backend.writtenTable("/out/show.csv")).toBeDefined();
  expect(write).toHaveBeenCalledWith("/out/show.csv", expect.anything(), "create");
  expect(notice()).toBe("Exported 4 cues to show.csv.");

  const tab = await start(app);
  await app.user.click(tab.getByRole("radio", { name: /TAB/ }));
  backend.queuePick("/out/other");
  await app.user.click(exportButton(tab));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(backend.writtenTable("/out/other.tsv")?.delimiter).toBe("tab");
});

test("a name that already ends like the format is written as it is, with replace", async () => {
  const backend = new MemoryBackend();
  const write = vi.spyOn(backend, "writeTable");
  const app = await open(backend);
  for (const [format, name] of [
    [/^CSV/, "/out/A.CSV"],
    [/TAB/, "/out/b.tab"],
    [/TAB/, "/out/c.TXT"],
    [/TAB/, "/out/d.tsv"],
    [/Reaper/, "/out/e.csv"],
    [/ChamSys/, "/out/f.csv"],
  ] as const) {
    const dialog = await start(app);
    await app.user.click(dialog.getByRole("radio", { name: format }));
    backend.queuePick(name);
    await app.user.click(exportButton(dialog));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    if (format.source === "Reaper" || format.source === "ChamSys") {
      expect(write).toHaveBeenLastCalledWith(name, expect.anything(), "replace", { bom: false });
    } else {
      expect(write).toHaveBeenLastCalledWith(name, expect.anything(), "replace");
    }
    expect(backend.writtenTable(name)).toBeDefined();
  }
});

test("a CSV name does not count .tsv as its own ending", async () => {
  const backend = new MemoryBackend();
  const app = await open(backend);
  const dialog = await start(app);
  backend.queuePick("/out/show.tsv");
  await app.user.click(exportButton(dialog));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(backend.writtenTable("/out/show.tsv.csv")).toBeDefined();
});

test("a name with the extension added that is taken asks before it replaces the file", async () => {
  const backend = new MemoryBackend();
  const old: Table = { delimiter: "comma", rows: [["old"]] };
  backend.seedTable("/out/show.csv", old);
  const app = await open(backend);
  const dialog = await start(app);
  backend.queuePick("/out/show");
  await app.user.click(exportButton(dialog));
  const ask = within(await screen.findByRole("dialog", { name: "Replace 1 file?" }));
  expect(ask.getByText("show.csv")).toBeTruthy();
  expect(backend.writtenTable("/out/show.csv")).toEqual(old);
  await app.user.click(ask.getByRole("button", { name: "Keep it" }));
  // Back in the export dialog, nothing written.
  expect(screen.getByRole("dialog", { name: "Export Cues" })).toBeTruthy();
  expect(backend.writtenTable("/out/show.csv")).toEqual(old);
  backend.queuePick("/out/show");
  await app.user.click(exportButton(within(screen.getByRole("dialog"))));
  const again = within(await screen.findByRole("dialog", { name: "Replace 1 file?" }));
  await app.user.click(again.getByRole("button", { name: "Replace" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(backend.writtenTable("/out/show.csv")?.rows).toHaveLength(5);
  expect(notice()).toBe("Exported 4 cues to show.csv.");
});

test("leaving the save dialog without a name writes nothing and keeps the dialog open", async () => {
  const backend = new MemoryBackend();
  const write = vi.spyOn(backend, "writeTable");
  const app = await open(backend);
  const dialog = await start(app);
  backend.queuePick(null);
  await app.user.click(exportButton(dialog));
  expect(write).not.toHaveBeenCalled();
  expect(screen.getByRole("dialog", { name: "Export Cues" })).toBeTruthy();
  expect(exportButton(dialog).disabled).toBe(false);
});

test("a save dialog that fails says so and keeps the dialog open", async () => {
  const backend = new MemoryBackend();
  const write = vi.spyOn(backend, "writeTable");
  vi.spyOn(backend, "pickTableSavePath").mockRejectedValue({ code: "io", message: "no dialog" });
  const app = await open(backend);
  const dialog = await start(app);
  await app.user.click(exportButton(dialog));
  const alert = await dialog.findByRole("alert");
  expect(alert.textContent).toContain("The file could not be read or written.");
  expect(alert.textContent).toContain("no dialog");
  expect(write).not.toHaveBeenCalled();
  expect(exportButton(dialog).disabled).toBe(false);
});

test("a folder dialog that fails says so and keeps the dialog open", async () => {
  const backend = new MemoryBackend();
  const write = vi.spyOn(backend, "writeTable");
  vi.spyOn(backend, "pickFolder").mockRejectedValue(new Error("no dialog"));
  const app = await open(backend);
  const dialog = await start(app);
  await app.user.click(dialog.getByRole("checkbox", { name: "One file for each track" }));
  await app.user.click(exportButton(dialog));
  const alert = await dialog.findByRole("alert");
  expect(alert.textContent).toContain("no dialog");
  expect(write).not.toHaveBeenCalled();
  expect(screen.getByRole("dialog", { name: "Export Cues" })).toBeTruthy();
});

test("the save dialog opens in the folder of a project on Windows", async () => {
  const backend = new MemoryBackend();
  const pick = vi.spyOn(backend, "pickTableSavePath");
  const app = await open(backend);
  act(() => useSession.setState({ path: "C:\\Shows\\Tour\\a.cuebo" }));
  const dialog = await start(app);
  backend.queuePick("/out/x.csv");
  await app.user.click(exportButton(dialog));
  await waitFor(() => expect(pick).toHaveBeenCalledWith("C:\\Shows\\Tour\\a.csv", "csv"));
});

test("an untitled project gives the file the untitled name", async () => {
  const backend = new MemoryBackend();
  const pick = vi.spyOn(backend, "pickTableSavePath");
  const app = await open(backend);
  act(() => useSession.setState({ path: null }));
  const dialog = await start(app);
  backend.queuePick("/out/x.csv");
  await app.user.click(exportButton(dialog));
  await waitFor(() => expect(pick).toHaveBeenCalledWith("Untitled.csv", "csv"));
});

test("the folder dialog opens in the project's folder, or where the system likes without one", async () => {
  const backend = new MemoryBackend();
  const pick = vi.spyOn(backend, "pickFolder");
  const app = await open(backend);
  let dialog = await start(app);
  await app.user.click(dialog.getByRole("checkbox", { name: "One file for each track" }));
  backend.queuePick(null);
  await app.user.click(exportButton(dialog));
  await waitFor(() => expect(pick).toHaveBeenLastCalledWith("/shows/"));
  await app.user.click(dialog.getByRole("button", { name: "Cancel" }));
  act(() => useSession.setState({ path: null }));
  dialog = await start(app);
  await app.user.click(dialog.getByRole("checkbox", { name: "One file for each track" }));
  backend.queuePick(null);
  await app.user.click(exportButton(dialog));
  await waitFor(() => expect(pick).toHaveBeenLastCalledWith(undefined));
});

test("one file per track goes into the chosen folder and reports how many were written", async () => {
  const backend = new MemoryBackend();
  const app = await open(backend);
  const dialog = await start(app);
  await app.user.click(dialog.getByRole("checkbox", { name: "One file for each track" }));
  backend.queuePick("/out");
  await app.user.click(exportButton(dialog));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(backend.writtenTable("/out/a - 01 T1.csv")?.rows).toHaveLength(3);
  expect(backend.writtenTable("/out/a - 02 T2.csv")?.rows).toHaveLength(2);
  expect(backend.writtenTable("/out/a - 03 T3.csv")?.rows).toHaveLength(2);
  // The fourth track has no cue, so it gets no file of only a header.
  expect(backend.writtenTable("/out/a - 04 T4.csv")).toBeUndefined();
  expect(notice()).toBe("Exported 4 cues to 3 files in /out.");
});

test("files already in the folder are named and replaced only after a yes", async () => {
  const backend = new MemoryBackend();
  const old: Table = { delimiter: "comma", rows: [["old"]] };
  backend.seedTable("/out/a - 02 T2.csv", old);
  const app = await open(backend);
  const dialog = await start(app);
  await app.user.click(dialog.getByRole("checkbox", { name: "One file for each track" }));
  backend.queuePick("/out");
  await app.user.click(exportButton(dialog));
  const ask = within(await screen.findByRole("dialog", { name: "Replace 1 file?" }));
  expect(ask.getByText("a - 02 T2.csv")).toBeTruthy();
  // The others are written already; the one that was there is not touched yet.
  expect(backend.writtenTable("/out/a - 01 T1.csv")).toBeDefined();
  expect(backend.writtenTable("/out/a - 02 T2.csv")).toEqual(old);
  await app.user.click(ask.getByRole("button", { name: "Replace" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(backend.writtenTable("/out/a - 02 T2.csv")?.rows).toHaveLength(2);
  expect(notice()).toBe("Exported 4 cues to 3 files in /out.");
});

test("the replace question puts the keyboard on its Replace button", async () => {
  const backend = new MemoryBackend();
  backend.seedTable("/out/show.csv", { delimiter: "comma", rows: [["old"]] });
  const app = await open(backend);
  const dialog = await start(app);
  backend.queuePick("/out/show");
  await app.user.click(exportButton(dialog));
  const ask = within(await screen.findByRole("dialog", { name: "Replace 1 file?" }));
  // The dialog moves the keyboard in an effect, which can run after it is found.
  await waitFor(() =>
    expect(document.activeElement).toBe(ask.getByRole("button", { name: "Replace" })),
  );
  await app.user.click(ask.getByRole("button", { name: "Keep it" }));
  // Back in the export dialog the keyboard is in it again, not on the page.
  const back = screen.getByRole("dialog", { name: "Export Cues" });
  await waitFor(() => expect(back.contains(document.activeElement)).toBe(true));
});

test("a no to replacing keeps those files and reports the rest", async () => {
  const backend = new MemoryBackend();
  const old: Table = { delimiter: "comma", rows: [["old"]] };
  backend.seedTable("/out/a - 02 T2.csv", old);
  backend.seedTable("/out/a - 03 T3.csv", old);
  const app = await open(backend);
  const dialog = await start(app);
  await app.user.click(dialog.getByRole("checkbox", { name: "One file for each track" }));
  backend.queuePick("/out");
  await app.user.click(exportButton(dialog));
  const ask = within(await screen.findByRole("dialog", { name: "Replace 2 files?" }));
  await app.user.click(ask.getByRole("button", { name: "Keep them" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(backend.writtenTable("/out/a - 02 T2.csv")).toEqual(old);
  expect(backend.writtenTable("/out/a - 03 T3.csv")).toEqual(old);
  expect(backend.writtenTable("/out/a - 01 T1.csv")).toBeDefined();
  expect(notice()).toBe(
    "Exported 2 cues to 1 file in /out. 2 files that were already there were kept.",
  );
});

test("nothing ticked disables Export", async () => {
  const app = await open();
  const dialog = await start(app);
  for (const name of ["T1", "T2", "T3", "T4"]) await app.user.click(box(dialog, name));
  expect(exportButton(dialog).disabled).toBe(true);
  await app.user.click(dialog.getByRole("button", { name: "Select All" }));
  expect(exportButton(dialog).disabled).toBe(false);
  await app.user.click(box(dialog, "Lighting"));
  await app.user.click(box(dialog, "Sound"));
  expect(exportButton(dialog).disabled).toBe(true);
});

test("ticked tracks that hold no cue of the ticked types leave Export off", async () => {
  const app = await open();
  const dialog = await start(app);
  for (const name of ["T1", "T2", "T3"]) await app.user.click(box(dialog, name));
  expect(box(dialog, "T4").checked).toBe(true);
  expect(exportButton(dialog).disabled).toBe(true);
});

test("a write that fails says which file and why, and keeps the dialog open", async () => {
  const backend = new MemoryBackend();
  const real = backend.writeTable.bind(backend);
  vi.spyOn(backend, "writeTable").mockImplementation(async (path, table, mode) => {
    if (path.endsWith("a - 02 T2.csv")) throw { code: "io", message: "disk is full" };
    return real(path, table, mode);
  });
  const app = await open(backend);
  const dialog = await start(app);
  await app.user.click(dialog.getByRole("checkbox", { name: "One file for each track" }));
  backend.queuePick("/out");
  await app.user.click(exportButton(dialog));
  const alert = await dialog.findByRole("alert");
  expect(alert.textContent).toContain("a - 02 T2.csv");
  expect(alert.textContent).toContain("The file could not be read or written.");
  expect(alert.textContent).toContain("disk is full");
  expect(alert.textContent).toContain("1 file was written before");
  expect(screen.getByRole("dialog", { name: "Export Cues" })).toBeTruthy();
  expect(exportButton(dialog).disabled).toBe(false);
});

test("a single file that cannot be written says why too", async () => {
  const backend = new MemoryBackend();
  vi.spyOn(backend, "writeTable").mockRejectedValue({ code: "io", message: "read-only" });
  const app = await open(backend);
  const dialog = await start(app);
  backend.queuePick("/out/show.csv");
  await app.user.click(exportButton(dialog));
  const alert = await dialog.findByRole("alert");
  expect(alert.textContent).toContain("show.csv");
  expect(alert.textContent).toContain("read-only");
});

test("Export is off while writing, so it cannot be pressed twice", async () => {
  const backend = new MemoryBackend();
  let release: () => void = () => {};
  const real = backend.writeTable.bind(backend);
  const write = vi.spyOn(backend, "writeTable").mockImplementation(async (path, table, mode) => {
    await new Promise<void>((resolve) => {
      release = resolve;
    });
    return real(path, table, mode);
  });
  const app = await open(backend);
  const dialog = await start(app);
  backend.queuePick("/out/show.csv");
  await app.user.click(exportButton(dialog));
  await waitFor(() => expect(write).toHaveBeenCalledTimes(1));
  expect(exportButton(dialog).disabled).toBe(true);
  await app.user.click(exportButton(dialog));
  expect(write).toHaveBeenCalledTimes(1);
  release();
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
});

test("exporting changes nothing in the project: no undo step, no unsaved mark", async () => {
  const backend = new MemoryBackend();
  const app = await open(backend);
  const before = useDocument.getState();
  const dialog = await start(app);
  backend.queuePick("/out/show.csv");
  await app.user.click(exportButton(dialog));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  const after = useDocument.getState();
  expect(after.document).toBe(before.document);
  expect(after.canUndo).toBe(before.canUndo);
  expect(after.dirty).toBe(false);
  expect(after.selectedCueIds).toEqual(before.selectedCueIds);
});

test("Cancel writes nothing", async () => {
  const backend = new MemoryBackend();
  const write = vi.spyOn(backend, "writeTable");
  const app = await open(backend);
  const dialog = await start(app);
  await app.user.click(dialog.getByRole("button", { name: "Cancel" }));
  expect(write).not.toHaveBeenCalled();
  expect(useSession.getState().notice).toBeNull();
});

test("the dialog is in Vietnamese and the file's header stays English", async () => {
  const backend = new MemoryBackend();
  const app = await startApp(backend, "vi");
  backend.seedProject("/shows/a.cuebo", project());
  await act(() => app.services.lifecycle.openProject("/shows/a.cuebo"));
  await app.user.keyboard("{Control>}{Shift>}e{/Shift}{/Control}");
  const dialog = within(await screen.findByRole("dialog", { name: "Xuất cue" }));
  expect(dialog.getByRole("button", { name: "Xuất" })).toBeTruthy();
  backend.queuePick("/out/show.csv");
  await app.user.click(dialog.getByRole("button", { name: "Xuất" }));
  await waitFor(() => expect(backend.writtenTable("/out/show.csv")).toBeDefined());
  expect(backend.writtenTable("/out/show.csv")?.rows[0]).toEqual([...EXPORT_HEADER]);
});

test("reaper files have no bom", async () => {
  const backend = new MemoryBackend();
  const write = vi.spyOn(backend, "writeTable");
  const app = await open(backend);
  const dialog = await start(app);
  await app.user.click(dialog.getByRole("radio", { name: "Reaper markers (CSV)" }));
  backend.queuePick("/out/show.csv");
  await app.user.click(exportButton(dialog));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(backend.writtenBom("/out/show.csv")).toBe(false);
  expect(write).toHaveBeenCalledWith("/out/show.csv", expect.anything(), "replace", { bom: false });
});

test("csv files keep the bom", async () => {
  const backend = new MemoryBackend();
  const write = vi.spyOn(backend, "writeTable");
  const app = await open(backend);
  const dialog = await start(app);
  backend.queuePick("/out/show.csv");
  await app.user.click(exportButton(dialog));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(backend.writtenBom("/out/show.csv")).toBe(true);
  expect(write).toHaveBeenCalledWith("/out/show.csv", expect.anything(), "replace");
});

test("ChamSys MagicQ cues go to a CSV file in MagicQ's layout, with its hint and no bom", async () => {
  const backend = new MemoryBackend();
  const pick = vi.spyOn(backend, "pickTableSavePath");
  const write = vi.spyOn(backend, "writeTable");
  const app = await open(backend);
  const dialog = await start(app);
  expect(dialog.queryByText(/Import TC Timings/)).toBeNull();
  await app.user.click(dialog.getByRole("radio", { name: "ChamSys MagicQ (CSV)" }));
  expect(dialog.getByText(/Cue Stack › View TC › Import TC Timings › Make Cues/)).toBeTruthy();
  backend.queuePick("/out/show");
  await app.user.click(exportButton(dialog));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(pick).toHaveBeenCalledWith("/shows/a - MagicQ.csv", "csv");
  const table = backend.writtenTable("/out/show.csv") as Table;
  expect(table.rows[0]).toEqual([...CHAMSYS_HEADER]);
  expect(table.rows.slice(1).map((row) => row.slice(0, 2))).toEqual([
    ["00:00:01.00", "one"],
    ["00:00:01.00", "three"],
    ["00:00:02.00", "two"],
    ["00:00:03.00", "four"],
  ]);
  expect(backend.writtenBom("/out/show.csv")).toBe(false);
  expect(write).toHaveBeenCalledWith("/out/show.csv", expect.anything(), "create", { bom: false });
});

test("grandMA3 writes one timecode XML per track into a folder, with its hint", async () => {
  const backend = new MemoryBackend();
  const write = vi.spyOn(backend, "writeText");
  const app = await open(backend);
  const dialog = await start(app);
  expect(dialog.queryByText(/Import Timecode/)).toBeNull();
  await app.user.click(dialog.getByRole("radio", { name: "grandMA3 (timecode XML)" }));
  expect(
    dialog.getByText(/Record the cues on the console first, then Import Timecode/),
  ).toBeTruthy();
  const each = box(dialog, "One file for each track");
  expect(each.checked).toBe(true);
  expect(each.disabled).toBe(true);
  backend.queuePick("/out");
  await app.user.click(exportButton(dialog));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  const text = backend.writtenText("/out/a - T1 - grandMA3 TC1.xml") ?? "";
  expect(text.startsWith('\uFEFF<?xml version="1.0" encoding="UTF-8"?>\n')).toBe(true);
  expect(text).toContain('Target="ShowData.DataPools.Default.Sequences.1"');
  expect(backend.writtenText("/out/a - T3 - grandMA3 TC3.xml")).toContain("0.6.2.");
  expect(backend.writtenText("/out/a - T4 - grandMA3 TC4.xml")).toBeUndefined();
  expect(write).toHaveBeenCalledWith("/out/a - T2 - grandMA3 TC2.xml", expect.anything(), "create");
  expect(notice()).toBe("Exported 4 cues to 3 files in /out.");
});

test("grandMA2 writes a timecode and a sequence XML per track into a folder, with its hint", async () => {
  const backend = new MemoryBackend();
  const app = await open(backend);
  const dialog = await start(app);
  await app.user.click(dialog.getByRole("radio", { name: "grandMA2 (timecode XML)" }));
  expect(dialog.getByText(/the sequence must hold exactly these cue numbers/)).toBeTruthy();
  const each = box(dialog, "One file for each track");
  expect(each.checked).toBe(true);
  expect(each.disabled).toBe(true);
  backend.queuePick("/out");
  await app.user.click(exportButton(dialog));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  const text = backend.writtenText("/out/a - T1 - grandMA2 TC1.xml") ?? "";
  expect(text.startsWith('\uFEFF<?xml version="1.0" encoding="utf-8"?>\n<MA ')).toBe(true);
  expect(backend.writtenText("/out/a - T1 - grandMA2 Seq1.xml")).toContain('<Sequ index="0"');
  expect(backend.writtenText("/out/a - T3 - grandMA2 TC3.xml")).toContain('<Object name="T3 1.3">');
  expect(backend.writtenText("/out/a - T4 - grandMA2 TC4.xml")).toBeUndefined();
  expect(notice()).toBe("Exported 4 cues to 6 files in /out.");
});

test("a grandMA2 timecode and its sequence are kept or replaced together", async () => {
  const backend = new MemoryBackend();
  await backend.writeText("/out/a - T2 - grandMA2 TC2.xml", "old", "create");
  const app = await open(backend);
  const dialog = await start(app);
  await app.user.click(dialog.getByRole("radio", { name: "grandMA2 (timecode XML)" }));
  backend.queuePick("/out");
  await app.user.click(exportButton(dialog));
  const ask = within(await screen.findByRole("dialog", { name: "Replace 1 file?" }));
  expect(ask.getAllByRole("listitem").map((item) => item.textContent)).toEqual([
    "a - T2 - grandMA2 TC2.xml",
  ]);
  expect(
    ask.getByText("Kept or replaced with them, as their pair: a - T2 - grandMA2 Seq2.xml"),
  ).toBeTruthy();
  await app.user.click(ask.getByRole("button", { name: "Keep them" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(backend.writtenText("/out/a - T2 - grandMA2 TC2.xml")).toBe("old");
  expect(backend.writtenText("/out/a - T2 - grandMA2 Seq2.xml")).toBeUndefined();
  expect(backend.writtenText("/out/a - T1 - grandMA2 Seq1.xml")).toContain("<Sequ");
  expect(notice()).toContain("1 file that was already there was kept.");
});

test("a grandMA2 file that is there but cannot be read counts as there", async () => {
  const backend = new MemoryBackend();
  const read = backend.readText.bind(backend);
  vi.spyOn(backend, "readText").mockImplementation((path) =>
    path.endsWith("Seq3.xml") ? Promise.reject({ code: "notText", message: "binary" }) : read(path),
  );
  const app = await open(backend);
  const dialog = await start(app);
  await app.user.click(dialog.getByRole("radio", { name: "grandMA2 (timecode XML)" }));
  backend.queuePick("/out");
  await app.user.click(exportButton(dialog));
  const ask = within(await screen.findByRole("dialog", { name: "Replace 1 file?" }));
  expect(ask.getByText(/as their pair: a - T3 - grandMA2 TC3.xml/)).toBeTruthy();
  expect(backend.writtenText("/out/a - T3 - grandMA2 TC3.xml")).toBeUndefined();
});

test("a grandMA2 sequence that fails after its timecode was written says the pair is broken", async () => {
  const backend = new MemoryBackend();
  const write = backend.writeText.bind(backend);
  vi.spyOn(backend, "writeText").mockImplementation((path, text, mode) =>
    path.endsWith("Seq1.xml")
      ? Promise.reject({ code: "io", message: "disk full" })
      : write(path, text, mode),
  );
  const app = await open(backend);
  const dialog = await start(app);
  await app.user.click(dialog.getByRole("radio", { name: "grandMA2 (timecode XML)" }));
  backend.queuePick("/out");
  await app.user.click(exportButton(dialog));
  const alert = await dialog.findByRole("alert");
  expect(alert.textContent).toContain("Could not write a - T1 - grandMA2 Seq1.xml");
  expect(alert.textContent).toContain(
    "a - T1 - grandMA2 TC1.xml was written without it: import neither until both are written.",
  );
});

test("a grandMA3 file already in the folder is replaced only after a yes", async () => {
  const backend = new MemoryBackend();
  await backend.writeText("/out/a - T2 - grandMA3 TC2.xml", "old", "create");
  const app = await open(backend);
  const dialog = await start(app);
  await app.user.click(dialog.getByRole("radio", { name: "grandMA3 (timecode XML)" }));
  backend.queuePick("/out");
  await app.user.click(exportButton(dialog));
  const ask = within(await screen.findByRole("dialog", { name: "Replace 1 file?" }));
  expect(backend.writtenText("/out/a - T2 - grandMA3 TC2.xml")).toBe("old");
  await app.user.click(ask.getByRole("button", { name: "Replace" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(backend.writtenText("/out/a - T2 - grandMA3 TC2.xml")).toContain("<GMA3");
});

test("the printable sheet goes to one HTML file through the save dialog, with its hint", async () => {
  const backend = new MemoryBackend();
  const pick = vi.spyOn(backend, "pickTableSavePath");
  const app = await open(backend);
  const dialog = await start(app);
  await app.user.click(dialog.getByRole("radio", { name: "Printable sheet (HTML)" }));
  expect(
    dialog.getByText(/Open the file in a web browser, then Print or Save as PDF/),
  ).toBeTruthy();
  expect(dialog.getByRole("status").textContent).toBe("4 cues will be written to 1 file.");
  backend.queuePick("/out/sheet");
  await app.user.click(exportButton(dialog));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(pick).toHaveBeenCalledWith("/shows/a - cue sheet.html", "html");
  const text = backend.writtenText("/out/sheet.html") ?? "";
  expect(text.startsWith("<!DOCTYPE html>")).toBe(true);
  expect(text).toContain("<h2>T3</h2>");
  expect(notice()).toBe("Exported 4 cues to sheet.html.");
});

test("the printable sheet carries the time of the click, not of opening the dialog", async () => {
  vi.useFakeTimers({ toFake: ["Date"] });
  try {
    vi.setSystemTime(new Date(2026, 11, 22, 9, 0));
    const backend = new MemoryBackend();
    const app = await open(backend);
    const dialog = await start(app);
    await app.user.click(dialog.getByRole("radio", { name: "Printable sheet (HTML)" }));
    vi.setSystemTime(new Date(2026, 11, 22, 9, 41));
    backend.queuePick("/out/sheet.html");
    await app.user.click(exportButton(dialog));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    const text = backend.writtenText("/out/sheet.html") ?? "";
    expect(text).toContain("Exported 2026-12-22 09:41");
  } finally {
    vi.useRealTimers();
  }
});

test("a type hidden on some tracks is ticked while a chosen track shows it", async () => {
  const base = project();
  const sound = base.cueTypes[1]?.id ?? "";
  const doc = {
    ...base,
    tracks: base.tracks.map((track, i) =>
      i === 0 ? { ...track, hiddenCueTypes: [...track.hiddenCueTypes, sound] } : track,
    ),
  };
  const app = await open(new MemoryBackend(), doc);
  const dialog = await start(app);
  expect(box(dialog, "Sound").checked).toBe(true);
  for (const name of ["T2", "T3", "T4"]) await app.user.click(box(dialog, name));
  expect(box(dialog, "Sound (hidden)")).toBeTruthy();
});

const EOS = "ETC Eos (send over the network)";
const sendButton = (dialog: ReturnType<typeof within>) =>
  dialog.getByRole("button", { name: "Send" }) as HTMLButtonElement;

async function startEos(app: App) {
  const dialog = await start(app);
  await app.user.click(dialog.getByRole("radio", { name: EOS }));
  return dialog;
}

// Track 1 at 29.97 drop-frame, with two cues both numbered 5.
function clashing() {
  const doc = project();
  const tracks = doc.tracks.map((track, i) =>
    i === 0 ? { ...track, frameRate: "29.97" as const } : track,
  );
  const cues = doc.cues.map((cue) =>
    cue.id === "a" || cue.id === "b" ? { ...cue, number: "5" } : cue,
  );
  return { ...doc, tracks, cues };
}

test("ETC Eos asks for an address and a port instead of files, and its button sends", async () => {
  const app = await open();
  const dialog = await startEos(app);
  expect((dialog.getByRole("textbox", { name: "Address" }) as HTMLInputElement).value).toBe("");
  expect((dialog.getByRole("textbox", { name: "Port" }) as HTMLInputElement).value).toBe("3037");
  expect(dialog.queryByRole("checkbox", { name: "One file for each track" })).toBeNull();
  expect(dialog.queryByRole("button", { name: "Export" })).toBeNull();
  expect(dialog.getByText(/must be in Live/)).toBeTruthy();
});

test("Send is off while the address is empty", async () => {
  const app = await open();
  const dialog = await startEos(app);
  expect(sendButton(dialog).disabled).toBe(true);
  await app.user.type(dialog.getByRole("textbox", { name: "Address" }), "  ");
  expect(sendButton(dialog).disabled).toBe(true);
  await app.user.type(dialog.getByRole("textbox", { name: "Address" }), "10.0.0.5");
  expect(sendButton(dialog).disabled).toBe(false);
});

test("a send gives eosSend the address, the port and the messages, and remembers both", async () => {
  const backend = new MemoryBackend();
  const app = await open(backend);
  const dialog = await startEos(app);
  await app.user.type(dialog.getByRole("textbox", { name: "Address" }), "10.0.0.5");
  const port = dialog.getByRole("textbox", { name: "Port" });
  await app.user.clear(port);
  await app.user.type(port, "3032{Enter}");
  await app.user.click(sendButton(dialog));
  await waitFor(() => expect(backend.eosSent).toHaveLength(1));
  const doc = useDocument.getState().document;
  const shown = doc.cues.filter((cue) => cue.typeId !== doc.cueTypes[2]?.id);
  const { messages } = eosMessages(doc, shown);
  expect(backend.eosSent[0]).toEqual({ host: "10.0.0.5", port: 3032, messages });
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(notice()).toBe(`Sent ${messages.length} commands to 10.0.0.5.`);
  expect(useSettings.getState().settings.exchange.eos).toEqual({ host: "10.0.0.5", port: 3032 });
});

test("the Eos warnings are shown before sending", async () => {
  const app = await open(new MemoryBackend(), clashing());
  const dialog = await startEos(app);
  expect(
    dialog.getByText(
      "Track T1 is 29.97 drop-frame; Eos event lists only run at 24, 25 or 30, so it is sent at 30.",
    ),
  ).toBeTruthy();
  expect(dialog.getByText("Track T1 has two cues numbered 5.")).toBeTruthy();
});

test("a console that cannot be reached or stays in Blind says so", async () => {
  const backend = new MemoryBackend();
  const send = vi.spyOn(backend, "eosSend");
  const app = await open(backend);
  const dialog = await startEos(app);
  await app.user.type(dialog.getByRole("textbox", { name: "Address" }), "eos.local");
  send.mockRejectedValueOnce({ code: "unreachable", message: "connection refused" });
  await app.user.click(sendButton(dialog));
  expect((await dialog.findByRole("alert")).textContent).toBe(
    "Could not reach eos.local:3037. connection refused",
  );
  send.mockRejectedValueOnce({ code: "notLive", message: "blind" });
  await app.user.click(sendButton(dialog));
  await waitFor(() =>
    expect(dialog.getByRole("alert").textContent).toBe(
      "The console did not switch to Live; close Blind and try again.",
    ),
  );
});

test("errors from the console are listed, five at most, and missing replies are noted", async () => {
  const backend = new MemoryBackend();
  const errors = ["e1", "e2", "e3", "e4", "e5", "e6", "e7"];
  vi.spyOn(backend, "eosSend").mockResolvedValueOnce({ sent: 40, errors, complete: false });
  const app = await open(backend);
  const dialog = await startEos(app);
  await app.user.type(dialog.getByRole("textbox", { name: "Address" }), "10.0.0.5");
  await app.user.click(sendButton(dialog));
  const text = (await dialog.findByRole("alert")).textContent ?? "";
  expect(text).toContain("Sent 40 commands to 10.0.0.5.");
  expect(text).toContain("e1; e2; e3; e4; e5 and 2 more.");
  expect(text).not.toContain("e6");
  expect(text).toContain("Not every reply from the console was read.");
});

test("grandMA3 shows its warnings too", async () => {
  const app = await open(new MemoryBackend(), clashing());
  const dialog = await start(app);
  expect(dialog.queryByText("Track T1 has two cues numbered 5.")).toBeNull();
  await app.user.click(dialog.getByRole("radio", { name: "grandMA3 (timecode XML)" }));
  expect(dialog.getByText("Track T1 has two cues numbered 5.")).toBeTruthy();
});

test("a peer that does not answer as Eos, and a send that breaks off, say so with the detail", async () => {
  const backend = new MemoryBackend();
  const send = vi.spyOn(backend, "eosSend");
  const app = await open(backend);
  const dialog = await startEos(app);
  await app.user.type(dialog.getByRole("textbox", { name: "Address" }), "eos.local");
  const alertAfter = async (failure: { code: string; message: string }) => {
    send.mockRejectedValueOnce(failure);
    await app.user.click(sendButton(dialog));
    await waitFor(() => expect(sendButton(dialog).disabled).toBe(false));
    return dialog.getByRole("alert").textContent;
  };
  expect(await alertAfter({ code: "noReply", message: "closed" })).toBe(
    "eos.local:3037 accepted the connection but did not answer as an Eos console.",
  );
  const stopped = "Sending to eos.local stopped; some commands may already be on the console.";
  expect(await alertAfter({ code: "io", message: "broken pipe" })).toBe(`${stopped} broken pipe`);
  expect(await alertAfter({ code: "invalid", message: "text too long" })).toBe(
    `${stopped} text too long`,
  );
});

test("the formats are off while a send runs, and a new format clears the last error", async () => {
  const backend = new MemoryBackend();
  let finish: (failure: unknown) => void = () => {};
  vi.spyOn(backend, "eosSend").mockImplementationOnce(
    () =>
      new Promise((_, reject) => {
        finish = reject;
      }),
  );
  const app = await open(backend);
  const dialog = await startEos(app);
  await app.user.type(dialog.getByRole("textbox", { name: "Address" }), "eos.local");
  await app.user.click(sendButton(dialog));
  const csv = dialog.getByRole("radio", { name: "CSV (comma-separated, for spreadsheets)" });
  expect((csv as HTMLInputElement).disabled).toBe(true);
  await act(async () => finish({ code: "unreachable", message: "refused" }));
  expect(dialog.getByRole("alert")).toBeTruthy();
  await app.user.click(csv);
  expect(dialog.queryByRole("alert")).toBeNull();
});

test("Send is off when nothing would be sent, and an unknown warning shows as it is", async () => {
  builtEos.next = { messages: [], warnings: ["mystery:T1"] };
  try {
    const app = await open();
    const dialog = await startEos(app);
    await app.user.type(dialog.getByRole("textbox", { name: "Address" }), "10.0.0.5");
    expect(sendButton(dialog).disabled).toBe(true);
    expect(dialog.getByText("mystery:T1")).toBeTruthy();
  } finally {
    builtEos.next = null;
  }
});
