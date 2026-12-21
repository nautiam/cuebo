import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { MemoryBackend } from "../backend/memory";
import type { BackendError } from "../backend/port";
import { useDocument } from "../document/store";
import { safeFileName } from "../exchange/exportRows";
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
  expect(write).toHaveBeenCalledWith(
    "a",
    "2026-12-15 21.30.05",
    useDocument.getState().document,
    "/shows/a.cuebo",
  );
});

test("an untitled project is backed up under the word for untitled", async () => {
  await begin(null);
  const write = vi.spyOn(backend, "backupProject");
  edit();
  await advance(5);
  expect(write.mock.calls[0]?.[0]).toBe("Untitled");
  // With no file, nothing tells it apart from another untitled project.
  expect(write.mock.calls[0]?.[3]).toBeNull();
});

test("an opened backup is backed up under the name of its project", async () => {
  await begin(null, false);
  const file = "/Backups/Tour 2026-12-15 21.30.05.cuebo";
  useSession.setState({ backupOf: "Tour", backupFile: file });
  const write = vi.spyOn(backend, "backupProject");
  edit();
  await advance(5);
  expect(write.mock.calls[0]?.[0]).toBe("Tour");
  // Its own set: not the old-style backups of the project, which are never deleted.
  expect(write.mock.calls[0]?.[3]).toBe(file);
});

test("an opened backup is not copied again until it is edited", async () => {
  const backups = await begin(null, false);
  useSession.setState({ backupOf: "Tour", backupBase: useDocument.getState().document });
  const write = vi.spyOn(backend, "backupProject");
  await advance(5);
  await advance(10);
  expect(write).not.toHaveBeenCalled();
  edit();
  await advance(5);
  expect(write).toHaveBeenCalledTimes(1);
  // Back Up Now writes it whenever asked, edited or not.
  useSession.setState({ backupBase: useDocument.getState().document });
  expect((await backups.runNow()).ok).toBe(true);
  expect(write).toHaveBeenCalledTimes(2);
});

test("an edit undone back to the opened backup is not copied either", async () => {
  await begin(null, false);
  useSession.setState({ backupOf: "Tour", backupBase: useDocument.getState().document });
  const write = vi.spyOn(backend, "backupProject");
  edit();
  useDocument.getState().undo();
  await advance(10);
  expect(write).not.toHaveBeenCalled();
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

const names: [string, string][] = [
  ["/shows/a.cuebo", "a"],
  ["/shows/A:B.cuebo", "A_B"],
  ["/shows/.ẩn.cuebo", "ẩn"],
  ["/shows/CON.tour.cuebo", "_CON.tour"],
  ["/shows/con.cuebo", "_con"],
  ["/shows/ a b .cuebo", "a b"],
  ["/shows/\u0001x\u007f.cuebo", "_x_"],
  ["/shows/...cuebo", "Untitled"],
];

test.each(names)("the name of %s is made safe: %s", async (path, expected) => {
  await begin(path);
  edit();
  await advance(5);
  expect(backend.backups().map((backup) => backup.name)).toEqual([expected]);
});

test("a name over 80 characters is backed up under its first 80", async () => {
  const long = `${"é".repeat(70)} ${"x".repeat(30)}`;
  await begin(`/shows/${long}.cuebo`);
  edit();
  await advance(5);
  const [backup] = backend.backups();
  expect([...(backup?.name ?? "")]).toHaveLength(80);
  expect(backup?.name).toBe([...long].slice(0, 80).join(""));
  expect(useSession.getState().backupProblem).toBeNull();
});

test("a name cut at 80 characters does not end in a space or a dot", async () => {
  await begin(`/shows/${"a".repeat(79)}. tour.cuebo`);
  edit();
  await advance(5);
  expect(backend.backups().map((backup) => backup.name)).toEqual(["a".repeat(79)]);
});

test("every cleaned name is one the backup folder takes", async () => {
  const nasty = [
    'a/b\\c:d*e?f"g<h>i|j',
    " . ",
    "CON",
    "com1.x",
    "lpt9",
    "x".repeat(300),
    "\u0085\u009fq",
    "..a..",
  ];
  await begin();
  for (const text of nasty) {
    const clean = safeFileName(text, "Untitled", 80);
    await expect(
      backend.backupProject(clean, "2026-12-15 21.30.05", sampleProject(), null),
    ).resolves.toBeTypeOf("string");
  }
});

test("a backup the folder refuses is reported, not thrown", async () => {
  await begin();
  vi.spyOn(backend, "backupProject").mockRejectedValue({ code: "invalidName", message: "no" });
  edit();
  await advance(5);
  expect(useSession.getState().backupProblem).toMatchObject({ code: "invalidName" });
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
