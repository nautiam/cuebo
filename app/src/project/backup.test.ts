import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { MemoryBackend } from "../backend/memory";
import type { BackendError } from "../backend/port";
import { useDocument } from "../document/store";
import { initI18n } from "../i18n";
import { initSettings, updateSection } from "../settings/store";
import { sampleProject } from "../test/app";
import { backupStamp, createBackups } from "./backup";
import { useSession } from "./session";

const MINUTE = 60_000;
const CLOCK = new Date(2026, 11, 15, 21, 30, 5);

let backend: MemoryBackend;
let stop: () => void = () => {};
let edits = 0;

async function begin(path: string | null = "/shows/a.cuebo", saved = true) {
  backend = new MemoryBackend();
  await initSettings(backend);
  initI18n("en");
  useDocument.getState().reset(sampleProject(["/m/a.wav"]), saved);
  useSession.setState({
    screen: "project",
    path,
    backupOf: null,
    backupProblem: null,
    notice: null,
  });
  const backups = createBackups(backend, () => CLOCK);
  stop = backups.start();
  return backups;
}

function edit() {
  const id = useDocument.getState().document.tracks[0]?.id ?? "";
  useDocument.getState().renameTrack(id, `Edited ${++edits}`);
}

const advance = (minutes: number) => vi.advanceTimersByTimeAsync(minutes * MINUTE);

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval", "setTimeout", "clearTimeout"] });
  edits = 0;
});

afterEach(() => {
  stop();
  vi.useRealTimers();
});

test("the stamp is local date and time with dots in the time", () => {
  expect(backupStamp(new Date(2026, 11, 15, 21, 30, 5))).toBe("2026-12-15 21.30.05");
  expect(backupStamp(new Date(2026, 0, 2, 3, 4, 5))).toBe("2026-01-02 03.04.05");
});

test("a changed, unsaved project is backed up after the interval", async () => {
  await begin();
  const write = vi.spyOn(backend, "backupProject");
  edit();
  await advance(4);
  expect(write).not.toHaveBeenCalled();
  await advance(1);
  expect(write).toHaveBeenCalledTimes(1);
  expect(write).toHaveBeenCalledWith("a", "2026-12-15 21.30.05", useDocument.getState().document);
});

test("an untitled project is backed up under the word for untitled", async () => {
  await begin(null);
  const write = vi.spyOn(backend, "backupProject");
  edit();
  await advance(5);
  expect(write.mock.calls[0]?.[0]).toBe("Untitled");
});

test("an opened backup is backed up under the name of its project", async () => {
  await begin(null, false);
  useSession.setState({ backupOf: "Tour" });
  const write = vi.spyOn(backend, "backupProject");
  await advance(5);
  expect(write.mock.calls[0]?.[0]).toBe("Tour");
});

test("nothing is written while nothing has changed since the last backup", async () => {
  await begin();
  const write = vi.spyOn(backend, "backupProject");
  edit();
  await advance(5);
  expect(write).toHaveBeenCalledTimes(1);
  await advance(10);
  expect(write).toHaveBeenCalledTimes(1);
  edit();
  await advance(5);
  expect(write).toHaveBeenCalledTimes(2);
});

test("a saved project with no changes is not backed up", async () => {
  await begin();
  const write = vi.spyOn(backend, "backupProject");
  await advance(30);
  expect(write).not.toHaveBeenCalled();
});

test("an edit undone back to the saved document is not backed up", async () => {
  await begin();
  const write = vi.spyOn(backend, "backupProject");
  edit();
  useDocument.getState().undo();
  await advance(10);
  expect(write).not.toHaveBeenCalled();
});

test("backing up does not mark the project saved or changed", async () => {
  await begin();
  edit();
  const before = useDocument.getState();
  await advance(5);
  const after = useDocument.getState();
  expect(backend.backups()).toHaveLength(1);
  expect(after.dirty).toBe(true);
  expect(after.history).toBe(before.history);
  expect(after.document).toBe(before.document);
  expect(after.canUndo).toBe(before.canUndo);
  expect(useSession.getState().path).toBe("/shows/a.cuebo");
});

test("with auto backup off nothing is written, and Back Up Now still works", async () => {
  const backups = await begin();
  await updateSection("backup", { enabled: false });
  const write = vi.spyOn(backend, "backupProject");
  edit();
  await advance(30);
  expect(write).not.toHaveBeenCalled();
  const result = await backups.runNow();
  expect(result).toEqual({
    ok: true,
    path: "/memory/Backups/a 2026-12-15 21.30.05.cuebo",
  });
  expect(write).toHaveBeenCalledTimes(1);
});

test("Back Up Now writes even when nothing has changed", async () => {
  const backups = await begin();
  const write = vi.spyOn(backend, "backupProject");
  expect((await backups.runNow()).ok).toBe(true);
  expect((await backups.runNow()).ok).toBe(true);
  expect(write).toHaveBeenCalledTimes(2);
});

test("a new interval takes effect without restarting", async () => {
  await begin();
  const write = vi.spyOn(backend, "backupProject");
  await updateSection("backup", { intervalMinutes: 1 });
  edit();
  await advance(1);
  expect(write).toHaveBeenCalledTimes(1);
  await updateSection("backup", { enabled: false });
  edit();
  await advance(10);
  expect(write).toHaveBeenCalledTimes(1);
  await updateSection("backup", { enabled: true, intervalMinutes: 2 });
  await advance(2);
  expect(write).toHaveBeenCalledTimes(2);
});

test("nothing is written on the start screen", async () => {
  await begin();
  useSession.setState({ screen: "start" });
  edit();
  const write = vi.spyOn(backend, "backupProject");
  await advance(30);
  expect(write).not.toHaveBeenCalled();
});

test("a backup that is still running is not started again", async () => {
  await begin();
  let finish: (path: string) => void = () => {};
  const write = vi.spyOn(backend, "backupProject").mockImplementation(
    () =>
      new Promise<string>((resolve) => {
        finish = resolve;
      }),
  );
  edit();
  await advance(5);
  await advance(10);
  expect(write).toHaveBeenCalledTimes(1);
  finish("/x");
  await advance(0);
  edit();
  await advance(5);
  expect(write).toHaveBeenCalledTimes(2);
});

test("stopping removes the timer", async () => {
  await begin();
  const write = vi.spyOn(backend, "backupProject");
  edit();
  stop();
  await advance(30);
  expect(write).not.toHaveBeenCalled();
});

test("a failed backup is reported once, and again only after one succeeds", async () => {
  await begin();
  const failure: BackendError = { code: "io", message: "disk is full" };
  const write = vi.spyOn(backend, "backupProject").mockRejectedValue(failure);
  const reports: unknown[] = [];
  const unsubscribe = useSession.subscribe((state, previous) => {
    if (state.backupProblem !== previous.backupProblem) reports.push(state.backupProblem);
  });
  edit();
  await advance(5);
  edit();
  await advance(5);
  edit();
  await advance(5);
  expect(write).toHaveBeenCalledTimes(3);
  expect(reports).toEqual([failure]);

  write.mockRestore();
  edit();
  await advance(5);
  expect(useSession.getState().backupProblem).toBeNull();
  expect(reports).toEqual([failure, null]);

  vi.spyOn(backend, "backupProject").mockRejectedValue(failure);
  edit();
  await advance(5);
  expect(reports).toEqual([failure, null, failure]);
  unsubscribe();
});

test("a name the system cannot store is a reported backup problem, not an uncaught error", async () => {
  await begin("/shows/bad..cuebo");
  edit();
  await advance(5);
  expect(useSession.getState().backupProblem).toMatchObject({ code: "invalidName" });
  expect(backend.backups()).toHaveLength(0);
});

test("a backup that fails when run by hand is returned, not put in the banner", async () => {
  const backups = await begin();
  vi.spyOn(backend, "backupProject").mockRejectedValue({ code: "io", message: "read-only" });
  const result = await backups.runNow();
  expect(result).toEqual({ ok: false, error: { code: "io", message: "read-only" } });
  expect(useSession.getState().backupProblem).toBeNull();
});

test("Back Up Now on the start screen does nothing", async () => {
  const backups = await begin();
  useSession.setState({ screen: "start" });
  const write = vi.spyOn(backend, "backupProject");
  expect((await backups.runNow()).ok).toBe(false);
  expect(write).not.toHaveBeenCalled();
});
