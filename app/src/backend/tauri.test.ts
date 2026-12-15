import { readFileSync } from "node:fs";
import { invoke } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";
import { beforeEach, expect, test, vi } from "vitest";
import { initI18n } from "../i18n";
import { DEFAULT_SETTINGS } from "./port";
import { decodeAnalysis, TauriBackend } from "./tauri";

const shell = vi.hoisted(() => ({
  onDrop: null as ((event: unknown) => void) | null,
  onClose: null as ((event: { preventDefault(): void }) => Promise<void>) | null,
  unlisten: vi.fn(),
  setTitle: vi.fn(),
}));

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: vi.fn() }));
vi.mock("@tauri-apps/api/webview", () => ({
  getCurrentWebview: () => ({
    onDragDropEvent(handler: (event: unknown) => void) {
      shell.onDrop = handler;
      return Promise.resolve(shell.unlisten);
    },
  }),
}));
vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => ({
    onCloseRequested(handler: (event: { preventDefault(): void }) => Promise<void>) {
      shell.onClose = handler;
      return Promise.resolve(shell.unlisten);
    },
    setTitle: shell.setTitle,
  }),
}));

beforeEach(() => {
  initI18n("en");
  shell.onDrop = null;
  shell.onClose = null;
});

function analysisBytes(min: number[], max: number[], claimedBuckets = min.length): ArrayBuffer {
  const buffer = new ArrayBuffer(24 + (min.length + max.length) * 4);
  const view = new DataView(buffer);
  view.setUint32(0, 44100, true);
  view.setUint32(4, 2, true);
  view.setBigUint64(8, 5_000_000_000n, true);
  view.setUint32(16, 256, true);
  view.setUint32(20, claimedBuckets, true);
  [...min, ...max].forEach((value, i) => {
    view.setFloat32(24 + i * 4, value, true);
  });
  return buffer;
}

test("analysis bytes decode into MediaAnalysis", async () => {
  const analysis = decodeAnalysis(analysisBytes([-0.5, -0.25, 0], [0.5, 0.75, 1]));
  expect(analysis.sampleRate).toBe(44100);
  expect(analysis.channels).toBe(2);
  // More frames than fit in 32 bits: over a day of audio.
  expect(analysis.frames).toBe(5_000_000_000);
  expect(analysis.framesPerBucket).toBe(256);
  expect([...analysis.min]).toEqual([-0.5, -0.25, 0]);
  expect([...analysis.max]).toEqual([0.5, 0.75, 1]);

  vi.mocked(invoke).mockResolvedValueOnce(analysisBytes([-1], [1]));
  const viaCommand = await new TauriBackend().analyzeMedia("/music/a.wav");
  expect(invoke).toHaveBeenLastCalledWith("media_analyze", { path: "/music/a.wav" });
  expect([...viaCommand.max]).toEqual([1]);
  // Some transports hand the bytes over as a typed array.
  vi.mocked(invoke).mockResolvedValueOnce(new Uint8Array(analysisBytes([-1], [0.5])));
  expect([...(await new TauriBackend().analyzeMedia("/music/a.wav")).max]).toEqual([0.5]);
});

test("analysis bytes of the wrong length are a decode error", async () => {
  expect(() => decodeAnalysis(new ArrayBuffer(10))).toThrow();
  vi.mocked(invoke).mockResolvedValueOnce(analysisBytes([-1, -1], [1, 1], 3));
  await expect(new TauriBackend().analyzeMedia("/music/a.wav")).rejects.toMatchObject({
    code: "decode",
  });
  vi.mocked(invoke).mockResolvedValueOnce("not bytes");
  await expect(new TauriBackend().analyzeMedia("/music/a.wav")).rejects.toMatchObject({
    code: "decode",
  });
});

test("a rejected command becomes a BackendError", async () => {
  const backend = new TauriBackend();
  vi.mocked(invoke).mockRejectedValueOnce({ code: "notAProject", message: "not a project" });
  await expect(backend.openProject("/a.txt")).rejects.toEqual({
    code: "notAProject",
    message: "not a project",
  });
  vi.mocked(invoke).mockRejectedValueOnce("command project_save not found");
  await expect(
    backend.saveProject("/a.cuebo", { tracks: [], cueTypes: [], cues: [] }),
  ).rejects.toEqual({ code: "io", message: "command project_save not found" });
  vi.mocked(invoke).mockRejectedValueOnce(new Error("ipc down"));
  await expect(backend.loadSettings()).rejects.toEqual({ code: "io", message: "ipc down" });
  vi.mocked(invoke).mockRejectedValueOnce({ code: "somethingNew", message: "?" });
  await expect(backend.loadSettings()).rejects.toEqual({ code: "io", message: "?" });
});

test("commands carry their arguments", async () => {
  const backend = new TauriBackend();
  const project = { tracks: [], cueTypes: [], cues: [] };
  const opened = { path: "/a.cuebo", project, media: [], backupOf: null };
  vi.mocked(invoke).mockResolvedValueOnce(opened);
  expect(await backend.openProject("/a.cuebo")).toBe(opened);
  expect(invoke).toHaveBeenLastCalledWith("project_open", { path: "/a.cuebo" });

  vi.mocked(invoke).mockResolvedValueOnce("/data/Backups/a 2026-12-15 21.30.05.cuebo");
  expect(await backend.backupProject("a", "2026-12-15 21.30.05", project)).toBe(
    "/data/Backups/a 2026-12-15 21.30.05.cuebo",
  );
  // The folder is the shell's to choose: only the name, the time and the project go over.
  expect(invoke).toHaveBeenLastCalledWith("project_backup", {
    name: "a",
    stamp: "2026-12-15 21.30.05",
    project,
  });
  vi.mocked(invoke).mockResolvedValueOnce("/data/Backups");
  expect(await backend.backupFolder()).toBe("/data/Backups");
  expect(invoke).toHaveBeenLastCalledWith("backup_folder", undefined);

  vi.mocked(invoke).mockResolvedValueOnce(null);
  await backend.saveProject("/a.cuebo", project);
  expect(invoke).toHaveBeenLastCalledWith("project_save", {
    path: "/a.cuebo",
    project,
    createNew: false,
  });
  await backend.saveProject("/a.cuebo", project, "create");
  expect(invoke).toHaveBeenLastCalledWith("project_save", {
    path: "/a.cuebo",
    project,
    createNew: true,
  });

  vi.mocked(invoke).mockResolvedValueOnce(["Tour"]);
  expect(await backend.listTemplates()).toEqual(["Tour"]);
  expect(invoke).toHaveBeenLastCalledWith("templates_list", undefined);
  const types = [{ name: "Smoke", color: "#112233" }];
  vi.mocked(invoke).mockResolvedValueOnce(types);
  expect(await backend.loadTemplate("Tour")).toBe(types);
  expect(invoke).toHaveBeenLastCalledWith("template_load", { name: "Tour" });
  vi.mocked(invoke).mockResolvedValueOnce(null);
  await backend.saveTemplate("Tour", types, "create");
  expect(invoke).toHaveBeenLastCalledWith("template_save", {
    name: "Tour",
    types,
    createNew: true,
  });

  vi.mocked(invoke).mockResolvedValueOnce(DEFAULT_SETTINGS);
  expect(await backend.loadSettings()).toBe(DEFAULT_SETTINGS);
  expect(invoke).toHaveBeenLastCalledWith("settings_load", undefined);

  vi.mocked(invoke).mockResolvedValueOnce(null);
  await backend.saveSettings(DEFAULT_SETTINGS);
  expect(invoke).toHaveBeenLastCalledWith("settings_save", { settings: DEFAULT_SETTINGS });
});

test("pickers filter by file type and turn a cancel into nothing chosen", async () => {
  const backend = new TauriBackend();
  vi.mocked(open).mockResolvedValueOnce("/shows/a.cuebo");
  expect(await backend.pickProjectToOpen()).toBe("/shows/a.cuebo");
  expect(open).toHaveBeenLastCalledWith({
    multiple: false,
    filters: [{ name: "Cuebo project", extensions: ["cuebo"] }],
  });
  vi.mocked(open).mockResolvedValueOnce(null);
  expect(await backend.pickProjectToOpen()).toBeNull();

  vi.mocked(save).mockResolvedValueOnce("/shows/New.cuebo");
  expect(await backend.pickProjectSavePath("New.cuebo")).toBe("/shows/New.cuebo");
  expect(save).toHaveBeenLastCalledWith({
    defaultPath: "New.cuebo",
    filters: [{ name: "Cuebo project", extensions: ["cuebo"] }],
  });

  vi.mocked(open).mockResolvedValueOnce(["/m/a.wav", "/m/b.mp3"]);
  expect(await backend.pickMediaFiles()).toEqual(["/m/a.wav", "/m/b.mp3"]);
  expect(open).toHaveBeenLastCalledWith({
    multiple: true,
    filters: [{ name: "Audio", extensions: ["wav", "mp3", "flac", "m4a", "aac", "ogg"] }],
  });
  vi.mocked(open).mockResolvedValueOnce(null);
  expect(await backend.pickMediaFiles()).toEqual([]);
});

test("dropped files reach the handler until it unsubscribes", async () => {
  const handler = vi.fn();
  const stop = new TauriBackend().onFilesDropped(handler);
  shell.onDrop?.({ payload: { type: "over", position: { x: 1, y: 1 } } });
  shell.onDrop?.({ payload: { type: "enter", paths: ["/m/a.wav"], position: { x: 1, y: 1 } } });
  expect(handler).not.toHaveBeenCalled();
  shell.onDrop?.({ payload: { type: "drop", paths: ["/m/a.wav"], position: { x: 1, y: 1 } } });
  expect(handler).toHaveBeenCalledWith(["/m/a.wav"]);
  stop();
  await vi.waitFor(() => expect(shell.unlisten).toHaveBeenCalledTimes(1));
});

test("the window closes only when the handler agrees", async () => {
  const backend = new TauriBackend();
  let allow = false;
  backend.onCloseRequested(async () => allow);
  const refused = { preventDefault: vi.fn() };
  await shell.onClose?.(refused);
  expect(refused.preventDefault).toHaveBeenCalledTimes(1);
  allow = true;
  const agreed = { preventDefault: vi.fn() };
  await shell.onClose?.(agreed);
  expect(agreed.preventDefault).not.toHaveBeenCalled();
});

test("the title goes to the window, and file names come from either kind of path", () => {
  const backend = new TauriBackend();
  backend.setWindowTitle("Show — Cuebo");
  expect(shell.setTitle).toHaveBeenCalledWith("Show — Cuebo");
  expect(backend.fileName("C:\\shows\\Mở màn.wav")).toBe("Mở màn.wav");
  expect(backend.fileName("/shows/a.cuebo")).toBe("a.cuebo");
});

test("readTable and writeTable pass the table through the shell command", async () => {
  const backend = new TauriBackend();
  const table = {
    delimiter: "comma" as const,
    rows: [
      ["Time", "Label"],
      ["0:01", "Mở màn"],
    ],
  };
  vi.mocked(invoke).mockResolvedValueOnce(table);
  expect(await backend.readTable("/in/cues.csv")).toBe(table);
  expect(invoke).toHaveBeenLastCalledWith("table_read", { path: "/in/cues.csv" });

  vi.mocked(invoke).mockResolvedValueOnce(null);
  await backend.writeTable("/out/cues.csv", table, "create");
  expect(invoke).toHaveBeenLastCalledWith("table_write", {
    path: "/out/cues.csv",
    table,
    bom: true,
    createNew: true,
  });
  const tab = { ...table, delimiter: "tab" as const };
  vi.mocked(invoke).mockResolvedValueOnce(null);
  await backend.writeTable("/out/cues.tab", tab, "replace");
  expect(invoke).toHaveBeenLastCalledWith("table_write", {
    path: "/out/cues.tab",
    table: tab,
    bom: false,
    createNew: false,
  });

  vi.mocked(invoke).mockClear();
  await expect(
    backend.writeTable("/out/x.csv", { ...table, delimiter: "semicolon" }, "replace"),
  ).rejects.toMatchObject({ code: "io" });
  expect(invoke).not.toHaveBeenCalled();
});

test("table and folder pickers filter by file type", async () => {
  const backend = new TauriBackend();
  vi.mocked(open).mockResolvedValueOnce("/in/cues.csv");
  expect(await backend.pickTableToImport()).toBe("/in/cues.csv");
  expect(open).toHaveBeenLastCalledWith({
    multiple: false,
    filters: [{ name: "Table", extensions: ["csv", "tsv", "tab", "txt"] }],
  });

  vi.mocked(save).mockResolvedValueOnce("/out/cues.csv");
  expect(await backend.pickTableSavePath("cues.csv", "csv")).toBe("/out/cues.csv");
  expect(save).toHaveBeenLastCalledWith({
    defaultPath: "cues.csv",
    filters: [{ name: "CSV", extensions: ["csv"] }],
  });
  vi.mocked(save).mockResolvedValueOnce(null);
  expect(await backend.pickTableSavePath("cues.tab", "tab")).toBeNull();
  expect(save).toHaveBeenLastCalledWith({
    defaultPath: "cues.tab",
    filters: [{ name: "TAB", extensions: ["tsv", "tab", "txt"] }],
  });

  vi.mocked(open).mockResolvedValueOnce("/out");
  expect(await backend.pickFolder()).toBe("/out");
  expect(open).toHaveBeenLastCalledWith({ directory: true, multiple: false });
});

const source = (path: string) => readFileSync(new URL(path, import.meta.url), "utf8");
const camel = (name: string) =>
  name.replace(/_([a-z])/g, (_, letter: string) => letter.toUpperCase());

// What tauri.ts sends, read from its source: command name and the keys of its argument object.
function calls(): Map<string, string[]> {
  const found = new Map<string, string[]>();
  for (const [, name, args] of source("./tauri.ts").matchAll(
    /call(?:<[^>]*>)?\("(\w+)"(?:, \{([^}]*)\})?/g,
  )) {
    const keys = (args ?? "")
      .split(",")
      .map((part) => part.split(":")[0]?.trim() ?? "")
      .filter(Boolean);
    found.set(name ?? "", keys.sort());
  }
  return found;
}

// What the shell takes: each registered command's parameters, minus the ones Tauri fills in.
function commands(): Map<string, string[]> {
  const registered = new Set(
    [...source("../../src-tauri/src/lib.rs").matchAll(/commands::(\w+)/g)].map(([, name]) => name),
  );
  const found = new Map<string, string[]>();
  const rust = source("../../src-tauri/src/commands.rs");
  for (const [, name, params] of rust.matchAll(/pub (?:async )?fn (\w+)\(([^)]*)\)/g)) {
    if (!registered.has(name)) continue;
    const names = (params ?? "")
      .split(",")
      .map((param) => param.trim())
      .filter((param) => param && !param.includes("AppHandle"))
      .map((param) => camel(param.split(":")[0]?.trim() ?? ""));
    found.set(name ?? "", names.sort());
  }
  return found;
}

test("every new command is called with the argument names the shell expects", () => {
  const sent = calls();
  const taken = commands();
  expect([...sent.keys()].sort()).toEqual([...taken.keys()].sort());
  for (const [name, keys] of sent) expect({ name, keys }).toEqual({ name, keys: taken.get(name) });
  expect(sent.get("table_write")).toEqual(["bom", "createNew", "path", "table"]);
  expect(sent.get("project_backup")).toEqual(["name", "project", "stamp"]);
});

test("an opened project carries backupOf", async () => {
  const backend = new TauriBackend();
  const project = { tracks: [], cueTypes: [], cues: [] };
  vi.mocked(invoke).mockResolvedValueOnce({
    path: "/data/Backups/Tour 2026-12-15 21.30.05.cuebo",
    project,
    media: [],
    backupOf: "Tour",
  });
  const opened = await backend.openProject("/data/Backups/Tour 2026-12-15 21.30.05.cuebo");
  expect(opened.backupOf).toBe("Tour");
  // The shell names the field in camelCase, as the interface reads it.
  expect(source("../../src-tauri/src/commands.rs")).toMatch(
    /#\[serde\(rename_all = "camelCase"\)\]\s*pub struct OpenedProject/,
  );
});
