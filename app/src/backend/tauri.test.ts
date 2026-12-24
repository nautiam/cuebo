import { readFileSync } from "node:fs";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { open, save } from "@tauri-apps/plugin-dialog";
import { beforeEach, expect, test, vi } from "vitest";
import { initI18n } from "../i18n";
import {
  type AudioPort,
  DEFAULT_SETTINGS,
  type EngineLevels,
  type EngineStatus,
  type EngineTrack,
  type EngineTransportState,
  type SlotMix,
} from "./port";
import { decodeAnalysis, TauriBackend } from "./tauri";

const shell = vi.hoisted(() => ({
  onDrop: null as ((event: unknown) => void) | null,
  onClose: null as ((event: { preventDefault(): void }) => Promise<void>) | null,
  unlisten: vi.fn(),
  setTitle: vi.fn(),
}));

const events = vi.hoisted(() => ({
  handlers: new Map<string, (event: { payload: unknown }) => void>(),
  unlisten: new Map<string, () => void>(),
  // Set to hold listen back until a test lets it resolve.
  pending: null as Promise<void> | null,
}));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
  Channel: class {
    onmessage: (message: unknown) => void = () => {};
  },
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (name: string, handler: (event: { payload: unknown }) => void) => {
    events.handlers.set(name, handler);
    if (events.pending) await events.pending;
    const unlisten = vi.fn(() => {
      events.handlers.delete(name);
    });
    events.unlisten.set(name, unlisten);
    return unlisten;
  }),
}));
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
  expect(invoke).toHaveBeenLastCalledWith("media_analyze", {
    path: "/music/a.wav",
    excludeChannels: [],
    analysisId: expect.any(Number),
  });
  expect([...viaCommand.max]).toEqual([1]);
  // Some transports hand the bytes over as a typed array.
  vi.mocked(invoke).mockResolvedValueOnce(new Uint8Array(analysisBytes([-1], [0.5])));
  expect([...(await new TauriBackend().analyzeMedia("/music/a.wav")).max]).toEqual([0.5]);
});

test("a file without sound keeps the shell's code", async () => {
  vi.mocked(invoke).mockRejectedValueOnce({
    code: "noAudio",
    message: "the file contains no audio",
  });
  await expect(new TauriBackend().analyzeMedia("/music/a.wav")).rejects.toEqual({
    code: "noAudio",
    message: "the file contains no audio",
  });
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
    backend.saveProject("/a.cuebo", {
      tracks: [],
      cueTypes: [],
      cues: [],
      cueTypeVisibility: "perTrack" as const,
    }),
  ).rejects.toEqual({ code: "io", message: "command project_save not found" });
  vi.mocked(invoke).mockRejectedValueOnce(new Error("ipc down"));
  await expect(backend.loadSettings()).rejects.toEqual({ code: "io", message: "ipc down" });
  vi.mocked(invoke).mockRejectedValueOnce({ code: "somethingNew", message: "?" });
  await expect(backend.loadSettings()).rejects.toEqual({ code: "io", message: "?" });
});

/** The last call of `command`: its body as JSON bytes, read back, and its headers. */
function sent(command: string) {
  const [name, body, options] = vi.mocked(invoke).mock.lastCall ?? [];
  expect(name).toBe(command);
  // Tauri sends any ArrayBuffer view as raw bytes.
  expect(ArrayBuffer.isView(body)).toBe(true);
  return {
    project: JSON.parse(new TextDecoder().decode(body as Uint8Array)),
    headers: (options as { headers?: unknown } | undefined)?.headers,
  };
}

test("a project goes over as bytes, with a Unicode path or name in ASCII headers", async () => {
  const backend = new TauriBackend();
  const project = {
    tracks: [],
    cueTypes: [{ id: "t", name: "Đèn", color: "#F2B33D", hidden: false, locked: false, osc: "" }],
    cues: [],
    cueTypeVisibility: "perTrack" as const,
  };
  vi.mocked(invoke).mockResolvedValueOnce(null);
  await backend.saveProject("/Nhạc/Đêm diễn 1.cuebo", project, "create");
  // The shell's test decodes these same strings.
  expect(sent("project_save")).toEqual({
    project,
    headers: {
      "Cuebo-Path": "%2FNh%E1%BA%A1c%2F%C4%90%C3%AAm%20di%E1%BB%85n%201.cuebo",
      "Cuebo-Create-New": "true",
    },
  });
  vi.mocked(invoke).mockResolvedValueOnce(null);
  await backend.saveProject("C:\\Users\\Tú\\Show 2026.cuebo", project);
  expect(sent("project_save").headers).toEqual({
    "Cuebo-Path": "C%3A%5CUsers%5CT%C3%BA%5CShow%202026.cuebo",
    "Cuebo-Create-New": "false",
  });
  vi.mocked(invoke).mockResolvedValueOnce("/b/Đêm diễn 2026-12-15 21.30.05.cuebo");
  await backend.backupProject("Đêm diễn", "2026-12-15 21.30.05", project, "/Tú/Đêm diễn.cuebo");
  expect(sent("project_backup").headers).toEqual({
    "Cuebo-Name": "%C4%90%C3%AAm%20di%E1%BB%85n",
    "Cuebo-Key": "%2FT%C3%BA%2F%C4%90%C3%AAm%20di%E1%BB%85n.cuebo",
    "Cuebo-Stamp": "2026-12-15%2021.30.05",
  });
});

test("a name that cannot be encoded is refused like any failed call, never thrown", async () => {
  const backend = new TauriBackend();
  const project = { tracks: [], cueTypes: [], cues: [], cueTypeVisibility: "perTrack" as const };
  vi.mocked(invoke).mockClear();
  // A lone surrogate, which a Windows file name can hold, has no UTF-8 form.
  const backup = backend.backupProject("\uD800", "2026-12-15 21.30.05", project, null);
  await expect(backup).rejects.toMatchObject({ code: "io" });
  await expect(backend.saveProject("/a\uDC00.cuebo", project)).rejects.toMatchObject({
    code: "io",
  });
  expect(invoke).not.toHaveBeenCalled();
});

test("commands carry their arguments", async () => {
  const backend = new TauriBackend();
  const project = { tracks: [], cueTypes: [], cues: [], cueTypeVisibility: "perTrack" as const };
  const opened = { path: "/a.cuebo", project, media: [], backupOf: null };
  vi.mocked(invoke).mockResolvedValueOnce(opened);
  expect(await backend.openProject("/a.cuebo")).toBe(opened);
  expect(invoke).toHaveBeenLastCalledWith("project_open", { path: "/a.cuebo" });

  vi.mocked(invoke).mockResolvedValueOnce("/data/Backups/a 2026-12-15 21.30.05.cuebo");
  expect(await backend.backupProject("a", "2026-12-15 21.30.05", project, null)).toBe(
    "/data/Backups/a 2026-12-15 21.30.05.cuebo",
  );
  // The folder is the shell's to choose: only the name, the time, the project and its file go
  // over, and an untitled project has no file.
  expect(sent("project_backup")).toEqual({
    project,
    headers: { "Cuebo-Name": "a", "Cuebo-Stamp": "2026-12-15%2021.30.05" },
  });
  vi.mocked(invoke).mockResolvedValueOnce("/data/Backups");
  expect(await backend.backupFolder()).toBe("/data/Backups");
  expect(invoke).toHaveBeenLastCalledWith("backup_folder", undefined);

  vi.mocked(invoke).mockResolvedValueOnce(null);
  await backend.saveProject("/a.cuebo", project);
  expect(sent("project_save")).toEqual({
    project,
    headers: { "Cuebo-Path": "%2Fa.cuebo", "Cuebo-Create-New": "false" },
  });
  await backend.saveProject("/a.cuebo", project, "create");
  expect(sent("project_save")).toEqual({
    project,
    headers: { "Cuebo-Path": "%2Fa.cuebo", "Cuebo-Create-New": "true" },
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

  vi.mocked(open).mockResolvedValueOnce("/m/click.flac");
  expect(await backend.pickSlotFile()).toBe("/m/click.flac");
  expect(open).toHaveBeenLastCalledWith({
    multiple: false,
    filters: [
      {
        name: "Audio and video",
        extensions: ["wav", "mp3", "flac", "m4a", "aac", "ogg", "mp4", "m4v", "webm", "mov"],
      },
    ],
  });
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

test("readTable, readText and writeTable pass through the shell command", async () => {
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

  vi.mocked(invoke).mockResolvedValueOnce("<GMA3/>");
  expect(await backend.readText("/in/show.xml")).toBe("<GMA3/>");
  expect(invoke).toHaveBeenLastCalledWith("text_read", { path: "/in/show.xml" });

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
    filters: [
      { name: "Table or grandMA timecode", extensions: ["csv", "tsv", "tab", "txt", "xml"] },
    ],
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
  vi.mocked(open).mockResolvedValueOnce("/shows/out");
  await backend.pickFolder("/shows/");
  expect(open).toHaveBeenLastCalledWith({
    directory: true,
    multiple: false,
    defaultPath: "/shows/",
  });
});

const source = (path: string) => readFileSync(new URL(path, import.meta.url), "utf8");
const camel = (name: string) =>
  name.replace(/_([a-z])/g, (_, letter: string) => letter.toUpperCase());

// What tauri.ts sends, read from its source: command name and the keys of its argument object.
function calls(): Map<string, string[]> {
  const found = new Map<string, string[]>();
  for (const [, name, args] of source("./tauri.ts").matchAll(
    /\b(?:call|callInOrder|callState|callMessages|send|ask|sendProject)(?:<[^>]*>)?\("(\w+)"(?:, \{([^}]*)\})?/g,
  )) {
    const keys = (args ?? "")
      .split(",")
      .map((part) => part.split(":")[0]?.trim() ?? "")
      .filter(Boolean);
    found.set(name ?? "", keys.sort());
  }
  return found;
}

// Rust parameters, split at the commas outside `<...>`: `State<'_, AudioHost>` stays whole.
function parameters(list: string): string[] {
  const found: string[] = [];
  let depth = 0;
  let current = "";
  for (const char of list) {
    if (char === "<") depth += 1;
    if (char === ">") depth -= 1;
    if (char === "," && depth === 0) {
      found.push(current.trim());
      current = "";
    } else current += char;
  }
  found.push(current.trim());
  return found.filter(Boolean);
}

// `Request` carries the body and headers: project_save and project_backup take bytes.
const filledByTauri = /^(?:AppHandle|State<|Window|WebviewWindow|Request<)/;

// What the shell takes: each registered command's parameters, minus the ones Tauri fills in.
function commands(): Map<string, string[]> {
  const handler = /generate_handler!\[([^\]]*)\]/.exec(source("../../src-tauri/src/lib.rs"));
  const registered = [
    ...(handler?.[1] ?? "").matchAll(
      /\b(commands|audio|export|eos|video|meter|menu|log|opened)::(\w+)/g,
    ),
  ].map(([, module, name]) => `${module}::${name}`);
  const found = new Map<string, string[]>();
  for (const module of [
    "commands",
    "audio",
    "export",
    "eos",
    "video",
    "meter",
    "menu",
    "log",
    "opened",
  ]) {
    const rust = source(`../../src-tauri/src/${module}.rs`);
    for (const [, name, params] of rust.matchAll(/pub (?:async )?fn (\w+)\(([^)]*)\)/g)) {
      if (!registered.includes(`${module}::${name}`)) continue;
      const names = parameters(params ?? "")
        .filter((param) => !filledByTauri.test(param.split(":").slice(1).join(":").trim()))
        .map((param) => camel(param.split(":")[0]?.trim() ?? ""));
      found.set(name ?? "", names.sort());
    }
  }
  return found;
}

test("the page sends the headers the shell reads", () => {
  const page = [...source("./tauri.ts").matchAll(/"(Cuebo-[A-Za-z-]+)"/g)].map(([, name]) =>
    name?.toLowerCase(),
  );
  const shell = [
    ...source("../../src-tauri/src/commands.rs").matchAll(/_HEADER: &str = "([a-z-]+)";/g),
  ].map(([, name]) => name);
  expect([...new Set(page)].sort()).toEqual([
    "cuebo-create-new",
    "cuebo-expected-stamp",
    "cuebo-key",
    "cuebo-name",
    "cuebo-path",
    "cuebo-stamp",
  ]);
  expect(shell.sort()).toEqual([...new Set(page)].sort());
});

test("every new command is called with the argument names the shell expects", () => {
  const sent = calls();
  const taken = commands();
  expect(sent.get("transport_set_next")).toEqual(["endAction", "next"]);
  expect(sent.get("transport_load")).toEqual(["endAction", "next", "seq", "track"]);
  expect([...sent.keys()].sort()).toEqual([...taken.keys()].sort());
  for (const [name, keys] of sent) {
    expect({ name, keys }).toEqual({ name, keys: taken.get(name) });
  }
  expect(sent.get("media_analyze")).toEqual(["analysisId", "excludeChannels", "path"]);
  expect(sent.get("media_analyze_cancel")).toEqual(["analysisId"]);
  expect(sent.get("media_scan_ltc")).toEqual(["path", "scanId"]);
  expect(sent.get("media_scan_ltc_cancel")).toEqual(["scanId"]);
  expect(sent.get("media_window")).toEqual([
    "excludeChannels",
    "frames",
    "path",
    "startFrame",
    "windowId",
  ]);
  expect(sent.get("media_window_cancel")).toEqual(["windowId"]);
  expect(sent.get("audio_export")).toEqual(["onProgress", "request"]);
  expect(sent.get("audio_export_cancel")).toEqual([]);
  expect(sent.get("eos_send")).toEqual(["host", "messages", "port"]);
  expect(sent.get("table_write")).toEqual(["bom", "createNew", "path", "table"]);
  expect(sent.get("project_backup")).toEqual([]);
  expect(sent.get("project_save")).toEqual([]);
  expect(sent.get("transport_seek")).toEqual(["positionSamples", "seq"]);
  expect(sent.get("audio_input_devices")).toEqual([]);
  expect(sent.get("midi_input_ports")).toEqual([]);
  expect(sent.get("engine_stop_chasing")).toEqual([]);
  expect(sent.get("osc_set_events")).toEqual(["events", "trackId"]);
  expect(sent.get("engine_set_loop")).toEqual(["range"]);
  expect(sent.get("osc_send_loop_state")).toEqual(["state"]);
  expect(sent.get("osc_send_status")).toEqual(["status"]);
  expect(sent.get("meter_watch")).toEqual(["on"]);
  expect(sent.get("engine_clear_cache")).toEqual([]);
  expect(sent.get("menu_set_accelerators")).toEqual(["items"]);
  expect(sent.get("menu_set_checked")).toEqual(["items"]);
  expect(sent.get("log_page_error")).toEqual(["message", "stack"]);
  expect(sent.get("engine_set_slot_mix")).toEqual(["mix", "trackId"]);
  for (const name of [
    "audio_devices",
    "midi_ports",
    "network_interfaces",
    "engine_status",
    "engine_levels",
    "transport_load",
    "transport_play",
    "transport_pause",
    "transport_seek",
    "transport_return_to_start",
  ]) {
    expect(taken.has(name), name).toBe(true);
  }
});

test("listing devices and MIDI ports runs off the main thread", () => {
  // Probing every audio device can take a second; on the main thread the window would freeze.
  const rust = source("../../src-tauri/src/audio.rs");
  for (const name of ["audio_devices", "midi_ports"]) {
    expect(rust, name).toMatch(new RegExp(`#\\[tauri::command\\(async\\)\\]\\s*pub fn ${name}\\(`));
  }
});

test("a video is served and given back by track and slot", async () => {
  const backend = new TauriBackend();
  vi.mocked(invoke).mockResolvedValueOnce(
    "http://127.0.0.1:4100/0123456789abcdef0123456789abcdef/t1/aux1?v=1",
  );
  expect(await backend.serveVideo("t1", "aux1", "/v/a.mp4")).toBe(
    "http://127.0.0.1:4100/0123456789abcdef0123456789abcdef/t1/aux1?v=1",
  );
  expect(invoke).toHaveBeenLastCalledWith("video_serve", {
    trackId: "t1",
    slot: "aux1",
    path: "/v/a.mp4",
  });
  vi.mocked(invoke).mockResolvedValueOnce(undefined);
  await backend.unserveVideo("t1", "aux2");
  expect(invoke).toHaveBeenLastCalledWith("video_unserve", { trackId: "t1", slot: "aux2" });
  vi.mocked(invoke).mockResolvedValueOnce(undefined);
  await backend.clearVideos();
  expect(invoke).toHaveBeenLastCalledWith("video_clear", undefined);
  expect(calls().get("video_serve")).toEqual(["path", "slot", "trackId"]);
});

test("the window may play only its own files and the registered videos", () => {
  const config = JSON.parse(source("../../src-tauri/tauri.conf.json"));
  const csp: string = config.app.security.csp;
  const media = csp.split(";").find((part) => part.trim().startsWith("media-src"));
  // The video server's origin is added when the app starts, with the one port it listens on.
  expect(media?.trim()).toBe("media-src 'self'");
  expect(csp).not.toMatch(/asset:|blob:|file:|127\.0\.0\.1|\*/);
  expect(source("../../src-tauri/Cargo.toml")).not.toMatch(/protocol-asset/);
  const shell = source("../../src-tauri/src/lib.rs");
  expect(shell).toMatch(/allow_media_from\(&csp\.to_string\(\), &origin\)/);
  expect(shell).not.toMatch(/register_\w*uri_scheme_protocol/);
});

test("an opened project carries backupOf", async () => {
  const backend = new TauriBackend();
  const project = { tracks: [], cueTypes: [], cues: [], cueTypeVisibility: "perTrack" as const };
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

const engineTrack: EngineTrack = {
  id: "t1",
  mediaPath: "/music/a.wav",
  sampleRate: 48000,
  frames: 480000,
  preRollSamples: 96000,
  frameRate: "29.97",
  offsetFrames: 107892,
  ltcChannels: [],
  mainGainDb: 0,
  aux: [null, null],
};

function audioPort(): AudioPort {
  const { audio } = new TauriBackend();
  if (!audio) throw new Error("the desktop backend has an audio port");
  return audio;
}

async function settle() {
  for (let i = 0; i < 5; i++) await Promise.resolve();
}

test("sends each transport command with its seq", async () => {
  const audio = audioPort();
  vi.mocked(invoke).mockClear().mockResolvedValue(null);
  audio.load(1, engineTrack);
  await settle();
  expect(invoke).toHaveBeenLastCalledWith("transport_load", {
    seq: 1,
    track: engineTrack,
    next: null,
    endAction: null,
  });
  audio.seek(2, 480);
  await settle();
  expect(invoke).toHaveBeenLastCalledWith("transport_seek", { seq: 2, positionSamples: 480 });
  audio.play(3);
  await settle();
  expect(invoke).toHaveBeenLastCalledWith("transport_play", { seq: 3 });
  audio.pause(4);
  await settle();
  expect(invoke).toHaveBeenLastCalledWith("transport_pause", { seq: 4 });
  audio.setReturnToStart(5, true);
  await settle();
  expect(invoke).toHaveBeenLastCalledWith("transport_return_to_start", { seq: 5, enabled: true });
  audio.load(6, null);
  await settle();
  expect(invoke).toHaveBeenLastCalledWith("transport_load", {
    seq: 6,
    track: null,
    next: null,
    endAction: null,
  });
  // The next track rides with the load, in the keys transport_set_next takes.
  const next = { ...engineTrack, id: "b" };
  audio.load(7, engineTrack, { next, endAction: "playNext" });
  await settle();
  expect(invoke).toHaveBeenLastCalledWith("transport_load", {
    seq: 7,
    track: engineTrack,
    next,
    endAction: "playNext",
  });
  expect(invoke).toHaveBeenCalledTimes(7);
});

test("the slot mix goes to the shell, and a refusal reaches the caller", async () => {
  const audio = audioPort();
  const mix: [SlotMix, SlotMix, SlotMix] = [
    { offsetSeconds: 0, gainDb: -3, muted: false },
    { offsetSeconds: 0.5, gainDb: 0, muted: true },
    { offsetSeconds: -0.25, gainDb: -60, muted: false },
  ];
  vi.mocked(invoke).mockClear().mockResolvedValueOnce(null);
  await audio.setSlotMix("t", mix);
  expect(invoke).toHaveBeenCalledExactlyOnceWith("engine_set_slot_mix", { trackId: "t", mix });
  vi.mocked(invoke).mockRejectedValueOnce("command engine_set_slot_mix not found");
  await expect(audio.setSlotMix("t", mix)).rejects.toEqual({
    code: "io",
    message: "command engine_set_slot_mix not found",
  });
});

/** Holds every command the page sends until the test answers it. */
function heldShell() {
  const answers: { resolve(): void; reject(reason: string): void }[] = [];
  vi.mocked(invoke)
    .mockClear()
    .mockImplementation(
      () =>
        new Promise((resolve, reject) => {
          answers.push({ resolve: () => resolve(null), reject });
        }),
    );
  return {
    sent: () => vi.mocked(invoke).mock.calls.map(([command]) => command),
    async answer(reason?: string) {
      const next = answers.shift();
      if (reason === undefined) next?.resolve();
      else next?.reject(reason);
      await settle();
    },
  };
}

test("a play waits until the shell has answered the pause before it", async () => {
  const audio = audioPort();
  const shell = heldShell();
  audio.pause(1);
  audio.play(2);
  await settle();
  expect(shell.sent()).toEqual(["transport_pause"]);
  await shell.answer();
  expect(shell.sent()).toEqual(["transport_pause", "transport_play"]);
  await shell.answer();
});

test("a transport command that fails lets the next one go", async () => {
  const audio = audioPort();
  const logged = vi.spyOn(console, "error").mockImplementation(() => {});
  const shell = heldShell();
  audio.pause(1);
  audio.play(2);
  await shell.answer("no engine");
  expect(logged).toHaveBeenCalledExactlyOnceWith("transport_pause", "no engine");
  expect(shell.sent()).toEqual(["transport_pause", "transport_play"]);
  await shell.answer();
  logged.mockRestore();
});

test("commands to the engine go one at a time, in the order they were given", async () => {
  const audio = audioPort();
  const shell = heldShell();
  const slot: SlotMix = { offsetSeconds: 0, gainDb: 0, muted: false };
  audio.load(1, engineTrack);
  const loop = audio.setLoop({ trackId: engineTrack.id, startSeconds: 1, endSeconds: 2 });
  const mix = audio.setSlotMix(engineTrack.id, [slot, slot, slot]);
  audio.seek(2, 480);
  audio.setNext(null, "stop");
  audio.play(3);
  const order = [
    "transport_load",
    "engine_set_loop",
    "engine_set_slot_mix",
    "transport_seek",
    "transport_set_next",
    "transport_play",
  ];
  for (let sent = 1; sent <= order.length; sent++) {
    await settle();
    expect(shell.sent()).toEqual(order.slice(0, sent));
    await shell.answer();
  }
  await Promise.all([loop, mix]);
});

test("a seek or a level not sent yet gives way to a newer one", async () => {
  const audio = audioPort();
  const shell = heldShell();
  const levels = { volumeDb: -3, ltcLevelDb: -12, ltcMuted: false };
  audio.setReturnToStart(1, true);
  audio.seek(2, 480);
  audio.setLevels({ ...levels, volumeDb: -9 });
  audio.seek(3, 960);
  audio.setLevels(levels);
  audio.seek(4, 1440);
  audio.pause(5);
  for (let left = 4; left > 0; left--) await shell.answer();
  expect(vi.mocked(invoke).mock.calls.slice(1)).toEqual([
    ["engine_levels", { levels }],
    ["transport_seek", { seq: 4, positionSamples: 1440 }],
    ["transport_pause", { seq: 5 }],
  ]);
});

test("a seek stays when another command stands between it and the newer one", async () => {
  const audio = audioPort();
  const shell = heldShell();
  audio.pause(1);
  audio.seek(2, 480);
  audio.play(3);
  audio.seek(4, 960);
  audio.load(5, engineTrack);
  audio.seek(6, 1440);
  for (let left = 6; left > 0; left--) await shell.answer();
  expect(shell.sent()).toEqual([
    "transport_pause",
    "transport_seek",
    "transport_play",
    "transport_seek",
    "transport_load",
    "transport_seek",
  ]);
});

test("a slot mix not sent yet gives way to a newer one of its track, and still settles", async () => {
  const audio = audioPort();
  const shell = heldShell();
  const slot: SlotMix = { offsetSeconds: 0, gainDb: 0, muted: false };
  const mix = (gainDb: number): [SlotMix, SlotMix, SlotMix] => [{ ...slot, gainDb }, slot, slot];
  audio.setReturnToStart(1, true);
  const given = [
    audio.setSlotMix("a", mix(-1)),
    audio.setSlotMix("b", mix(-2)),
    audio.setSlotMix("a", mix(-3)),
  ];
  for (let left = 3; left > 0; left--) await shell.answer();
  expect(vi.mocked(invoke).mock.calls.slice(1)).toEqual([
    ["engine_set_slot_mix", { trackId: "b", mix: mix(-2) }],
    ["engine_set_slot_mix", { trackId: "a", mix: mix(-3) }],
  ]);
  await Promise.all(given);
});

const CHASING = {
  ...DEFAULT_SETTINGS,
  timecodeIn: { ...DEFAULT_SETTINGS.timecodeIn, mode: "chase" as const },
};

test.each([
  ["transport_play", (audio: AudioPort) => audio.play(2)],
  ["transport_pause", (audio: AudioPort) => audio.pause(2)],
  ["transport_seek", (audio: AudioPort) => audio.seek(2, 480)],
])(
  "a save that turns Chase on waits for the %s before it, which would end the chase",
  async (command, move) => {
    const audio = audioPort();
    const backend = new TauriBackend();
    const shell = heldShell();
    audio.setReturnToStart(1, true);
    move(audio);
    const saved = backend.saveSettings(CHASING);
    await settle();
    for (let left = 3; left > 0; left--) await shell.answer();
    expect(shell.sent()).toEqual(["transport_return_to_start", command, "settings_save"]);
    await saved;
  },
);

test("a save without Chase does not wait for a play held by its messages", async () => {
  const audio = audioPort();
  const backend = new TauriBackend();
  const shell = heldShell();
  const events = audio.setOscEvents("t1", []);
  audio.play(1);
  audio.stopChasing();
  const saved = backend.saveSettings(DEFAULT_SETTINGS);
  await settle();
  const sent = shell.sent();
  for (let left = 4; left > 0; left--) await shell.answer();
  await Promise.all([events, saved]);
  expect(sent).toEqual(["osc_set_events", "settings_save"]);
});

test("a save waits for the stop of the chase before it, so Chase turned on again stays on", async () => {
  const audio = audioPort();
  const backend = new TauriBackend();
  const shell = heldShell();
  audio.load(1, engineTrack);
  audio.stopChasing();
  const saved = backend.saveSettings(CHASING);
  await settle();
  expect(shell.sent()).toEqual(["transport_load"]);
  await shell.answer();
  expect(shell.sent()).toEqual(["transport_load", "engine_stop_chasing"]);
  await shell.answer();
  expect(shell.sent()).toEqual(["transport_load", "engine_stop_chasing", "settings_save"]);
  await shell.answer();
  await saved;
});

test("a save waits for no other command to the engine, nor for a stop that failed", async () => {
  const audio = audioPort();
  const backend = new TauriBackend();
  const logged = vi.spyOn(console, "error").mockImplementation(() => {});
  const shell = heldShell();
  audio.stopChasing();
  await shell.answer("no engine");
  audio.setNext(null, "stop");
  const saved = backend.saveSettings(CHASING);
  await settle();
  expect(shell.sent()).toEqual(["engine_stop_chasing", "transport_set_next", "settings_save"]);
  await shell.answer();
  await shell.answer();
  await saved;
  logged.mockRestore();
});

test("the states sent over OSC go one at a time, in the order they were given", async () => {
  const audio = audioPort();
  const shell = heldShell();
  const status = { playing: true, volume: 128, chasing: false };
  const given = [
    audio.sendStatus(status),
    audio.sendStatus({ ...status, playing: false }),
    audio.sendLoopState({ on: true, startSeconds: 1, endSeconds: 2 }),
  ];
  const order = ["osc_send_status", "osc_send_status", "osc_send_loop_state"];
  for (let sent = 1; sent <= order.length; sent++) {
    await settle();
    expect(shell.sent()).toEqual(order.slice(0, sent));
    await shell.answer();
  }
  expect(invoke).toHaveBeenNthCalledWith(1, "osc_send_status", { status });
  await Promise.all(given);
});

test("an OSC command that fails reaches its caller and lets the next one go", async () => {
  const audio = audioPort();
  const shell = heldShell();
  const refused = audio.sendLoopState({ on: true, startSeconds: 2, endSeconds: 1 });
  const heard = expect(refused).rejects.toEqual({ code: "io", message: "no loop" });
  const next = audio.sendLoopState({ on: false, startSeconds: 0, endSeconds: 0 });
  await shell.answer("no loop");
  await heard;
  expect(shell.sent()).toEqual(["osc_send_loop_state", "osc_send_loop_state"]);
  await shell.answer();
  await next;
});

test("a play waits for the messages told before it, answered or refused", async () => {
  const audio = audioPort();
  const shell = heldShell();
  const first = audio.setOscEvents("t1", []);
  const second = audio.setOscEvents("t2", []);
  audio.play(1);
  audio.seek(2, 480);
  await settle();
  expect(shell.sent()).toEqual(["osc_set_events"]);
  await shell.answer();
  expect(shell.sent()).toEqual(["osc_set_events", "osc_set_events"]);
  const refused = expect(second).rejects.toMatchObject({ message: "no engine" });
  await shell.answer("no engine");
  await refused;
  expect(shell.sent().slice(2)).toEqual(["transport_play"]);
  await shell.answer();
  expect(shell.sent().slice(3)).toEqual(["transport_seek"]);
  await shell.answer();
  await first;
});

test("a play waits neither for the messages told after it nor for a state", async () => {
  const audio = audioPort();
  const shell = heldShell();
  audio.pause(1);
  audio.play(2);
  const state = audio.sendStatus({ playing: false, volume: 128, chasing: false });
  const events = audio.setOscEvents("t1", []);
  await shell.answer();
  expect(shell.sent()).toEqual([
    "transport_pause",
    "osc_send_status",
    "osc_set_events",
    "transport_play",
  ]);
  for (let left = 3; left > 0; left--) await shell.answer();
  await Promise.all([state, events]);
});

test("a pause does not wait for the messages of a track", async () => {
  const audio = audioPort();
  const shell = heldShell();
  const events = audio.setOscEvents("t1", []);
  audio.pause(1);
  await settle();
  expect(shell.sent()).toEqual(["osc_set_events", "transport_pause"]);
  await shell.answer();
  await shell.answer();
  await events;
});

test("a transport command that fails is logged, not thrown", async () => {
  const audio = audioPort();
  const logged = vi.spyOn(console, "error").mockImplementation(() => {});
  vi.mocked(invoke).mockRejectedValueOnce("command transport_play not found");
  expect(() => audio.play(1)).not.toThrow();
  await vi.waitFor(() => expect(logged).toHaveBeenCalled());
  logged.mockRestore();
});

test("asks for devices, MIDI ports, interfaces and status by their command names", async () => {
  const audio = audioPort();
  const devices = [{ name: "Speakers", channels: 2, isDefault: true }];
  vi.mocked(invoke).mockResolvedValueOnce(devices);
  expect(await audio.devices()).toBe(devices);
  expect(invoke).toHaveBeenLastCalledWith("audio_devices", undefined);
  vi.mocked(invoke).mockResolvedValueOnce(["IAC Bus 1"]);
  expect(await audio.midiPorts()).toEqual(["IAC Bus 1"]);
  expect(invoke).toHaveBeenLastCalledWith("midi_ports", undefined);
  const interfaces = [{ name: "eth0", address: "10.0.0.5", broadcast: "10.0.0.255" }];
  vi.mocked(invoke).mockResolvedValueOnce(interfaces);
  expect(await audio.networkInterfaces()).toBe(interfaces);
  expect(invoke).toHaveBeenLastCalledWith("network_interfaces", undefined);
  const status: EngineStatus = {
    device: null,
    problem: { code: "noDevice", message: "no output device" },
    mtc: { state: "off", message: null },
    artnet: { state: "off", message: null },
    virtualMidi: true,
    timecodeIn: { state: "off", rate: null, timecode: null, problem: null, otherTrackId: null },
  };
  vi.mocked(invoke).mockResolvedValueOnce(status);
  expect(await audio.status()).toBe(status);
  expect(invoke).toHaveBeenLastCalledWith("engine_status", undefined);
  // A query that fails rejects with a BackendError like the other commands.
  vi.mocked(invoke).mockRejectedValueOnce(new Error("ipc down"));
  await expect(audio.devices()).rejects.toEqual({ code: "io", message: "ipc down" });
});

test("passes transport and status events to the handlers", async () => {
  const audio = audioPort();
  const onState = vi.fn();
  const onStatus = vi.fn();
  audio.onTransport(onState);
  audio.onStatus(onStatus);
  expect(listen).toHaveBeenCalledWith("transport://state", expect.any(Function));
  expect(listen).toHaveBeenCalledWith("engine://status", expect.any(Function));
  const state: EngineTransportState = {
    seq: 4,
    status: "playing",
    trackId: "t1",
    positionSamples: 2400,
    sampleRate: 48000,
    driver: "app",
    loop: { startSeconds: 1.5, endSeconds: 4 },
    heardAtMs: 1765000000123.5,
  };
  events.handlers.get("transport://state")?.({ payload: state });
  expect(onState).toHaveBeenCalledWith(state);
  const status = { device: { name: "Speakers", channels: 2, sampleRate: 48000 } };
  events.handlers.get("engine://status")?.({ payload: status });
  expect(onStatus).toHaveBeenCalledWith(status);
  expect(onState).toHaveBeenCalledTimes(1);
});

test("meters are watched with meter_watch and heard from meter://levels", async () => {
  const audio = audioPort();
  vi.mocked(invoke).mockClear();
  vi.mocked(invoke).mockResolvedValueOnce(undefined);
  await audio.watchMeters(true);
  expect(invoke).toHaveBeenLastCalledWith("meter_watch", { on: true });
  vi.mocked(invoke).mockRejectedValueOnce("command meter_watch not allowed");
  await expect(audio.watchMeters(false)).rejects.toEqual({
    code: "io",
    message: "command meter_watch not allowed",
  });
  const heard = vi.fn();
  const stop = audio.onMeters(heard);
  expect(listen).toHaveBeenCalledWith("meter://levels", expect.any(Function));
  const slots = [
    { slot: 1, live: true, peaks: [0.5, 0.1235] },
    { slot: 2, live: false, peaks: [] },
  ];
  events.handlers.get("meter://levels")?.({ payload: { slots } });
  expect(heard).toHaveBeenCalledWith(slots);
  events.handlers.get("meter://levels")?.({ payload: { slots: [] } });
  expect(heard).toHaveBeenLastCalledWith([]);
  stop();
  await vi.waitFor(() => expect(events.unlisten.get("meter://levels")).toHaveBeenCalledTimes(1));
  expect(heard).toHaveBeenCalledTimes(2);
});

test("the cache is cleared with engine_clear_cache, which answers what went and what stayed", async () => {
  const audio = audioPort();
  const cleared = { removedBytes: 7_340_032, keptBytes: 1024, failed: null };
  vi.mocked(invoke).mockClear().mockResolvedValueOnce(cleared);
  expect(await audio.clearCache()).toEqual(cleared);
  expect(invoke).toHaveBeenLastCalledWith("engine_clear_cache", {});
  vi.mocked(invoke).mockRejectedValueOnce({ code: "io", message: "busy" });
  await expect(audio.clearCache()).rejects.toEqual({ code: "io", message: "busy" });
});

test("stops listening when unsubscribed, even before listen resolves", async () => {
  const audio = audioPort();
  let release = () => {};
  events.pending = new Promise((resolve) => {
    release = resolve;
  });
  const onState = vi.fn();
  const stop = audio.onTransport(onState);
  stop();
  // An event that slips in before listen resolves is not handed on.
  events.handlers.get("transport://state")?.({ payload: { seq: 1 } });
  expect(onState).not.toHaveBeenCalled();
  release();
  events.pending = null;
  await vi.waitFor(() => expect(events.unlisten.get("transport://state")).toHaveBeenCalledTimes(1));
  // Listening after resolve, then stopping, also unlistens.
  const later = audio.onStatus(vi.fn());
  await settle();
  later();
  await vi.waitFor(() => expect(events.unlisten.get("engine://status")).toHaveBeenCalledTimes(1));
});

test("sends levels without a seq", () => {
  const audio = audioPort();
  vi.mocked(invoke).mockClear().mockResolvedValue(null);
  const levels: EngineLevels = { volumeDb: -6, ltcLevelDb: -18, ltcMuted: true };
  audio.setLevels(levels);
  expect(invoke).toHaveBeenCalledTimes(1);
  expect(invoke).toHaveBeenLastCalledWith("engine_levels", { levels });
});

test("sends the next track and the end action without a seq", async () => {
  const audio = audioPort();
  vi.mocked(invoke).mockClear().mockResolvedValue(null);
  audio.setNext(engineTrack, "playNext");
  await settle();
  expect(invoke).toHaveBeenCalledTimes(1);
  expect(invoke).toHaveBeenLastCalledWith("transport_set_next", {
    next: engineTrack,
    endAction: "playNext",
  });
  audio.setNext(null, "stop");
  await settle();
  expect(invoke).toHaveBeenLastCalledWith("transport_set_next", { next: null, endAction: "stop" });
});

const exportRequest = {
  track: { ...engineTrack },
  layout: "ltcLeft" as const,
  ltcLevelDbfs: -18,
  outPath: "/out/a LTC left.wav",
  overwrite: true,
};

test("tauri backend passes a channel for the progress of an audio export", async () => {
  const backend = new TauriBackend();
  const seen: number[] = [];
  vi.mocked(invoke).mockClear();
  vi.mocked(invoke).mockImplementationOnce(async (_name, args) => {
    const channel = (args as { onProgress: { onmessage(fraction: number): void } }).onProgress;
    channel.onmessage(0.5);
    channel.onmessage(1);
    return { outPath: exportRequest.outPath, sampleRate: 48000, samples: 144000 };
  });
  const done = await backend.exportAudio(exportRequest, (fraction) => seen.push(fraction));
  expect(done).toEqual({ outPath: exportRequest.outPath, sampleRate: 48000, samples: 144000 });
  expect(seen).toEqual([0.5, 1]);
  expect(invoke).toHaveBeenLastCalledWith("audio_export", {
    request: exportRequest,
    onProgress: expect.anything(),
  });

  vi.mocked(invoke).mockResolvedValueOnce(null);
  await backend.cancelAudioExport();
  expect(invoke).toHaveBeenLastCalledWith("audio_export_cancel", {});
});

test("an audio export that fails rejects with the shell's code", async () => {
  const backend = new TauriBackend();
  for (const code of ["cancelled", "busy", "notFound", "io"]) {
    vi.mocked(invoke).mockRejectedValueOnce({ code, message: "m" });
    await expect(backend.exportAudio(exportRequest, () => {})).rejects.toEqual({
      code,
      message: "m",
    });
  }
});

test("an Eos send reports what came back, or why it could not reach a Live console", async () => {
  const backend = new TauriBackend();
  const messages = [{ address: "/eos/newcmd", text: "Event 1 / #" }];
  vi.mocked(invoke).mockResolvedValueOnce({ sent: 1, errors: [], complete: true });
  expect(await backend.eosSend("10.0.0.5", 3037, messages)).toEqual({
    sent: 1,
    errors: [],
    complete: true,
  });
  expect(invoke).toHaveBeenLastCalledWith("eos_send", { host: "10.0.0.5", port: 3037, messages });
  for (const code of ["unreachable", "notLive", "noReply", "invalid", "io"]) {
    vi.mocked(invoke).mockRejectedValueOnce({ code, message: "m" });
    await expect(backend.eosSend("10.0.0.5", 3037, messages)).rejects.toEqual({
      code,
      message: "m",
    });
  }
});

test("the audio save picker filters by wav", async () => {
  const backend = new TauriBackend();
  vi.mocked(save).mockResolvedValueOnce("/out/a LTC.wav");
  expect(await backend.pickAudioSavePath("a LTC.wav")).toBe("/out/a LTC.wav");
  expect(save).toHaveBeenLastCalledWith({
    defaultPath: "a LTC.wav",
    filters: [{ name: "WAV audio", extensions: ["wav"] }],
  });
});

test("writeText passes the text through the shell command", async () => {
  const backend = new TauriBackend();
  vi.mocked(invoke).mockResolvedValueOnce(null);
  await backend.writeText("/out/tc.xml", "\uFEFF<GMA3/>\n", "create");
  expect(invoke).toHaveBeenLastCalledWith("text_write", {
    path: "/out/tc.xml",
    text: "\uFEFF<GMA3/>\n",
    createNew: true,
  });
});

test("writeTable passes bom false", async () => {
  const backend = new TauriBackend();
  const table = { delimiter: "comma" as const, rows: [["#", "Name"]] };
  vi.mocked(invoke).mockResolvedValueOnce(null);
  await backend.writeTable("/out/markers.csv", table, "replace", { bom: false });
  expect(invoke).toHaveBeenLastCalledWith("table_write", {
    path: "/out/markers.csv",
    table,
    bom: false,
    createNew: false,
  });
});

// The 15 bytes after the waveform: u16 channel (0xFFFF none), u64 frame, u8 rate, u32 fps in 1/1000.
function withHint(channel: number, frame: bigint, rate: number, fpsMilli: number): ArrayBuffer {
  const base = new Uint8Array(analysisBytes([-1, -0.5], [1, 0.5]));
  const out = new Uint8Array(base.length + 15);
  out.set(base);
  const view = new DataView(out.buffer);
  view.setUint16(base.length, channel, true);
  view.setBigUint64(base.length + 2, frame, true);
  view.setUint8(base.length + 10, rate);
  view.setUint32(base.length + 11, fpsMilli, true);
  return out.buffer;
}

test("the LTC hint at the end of the analysis bytes is read", () => {
  const frame = 3600n * 25n;
  const found = decodeAnalysis(withHint(1, frame, 2, 25_000));
  expect(found.ltcHint).toEqual({ channel: 1, frame: 90_000, rate: "25", measuredFps: 25 });
  expect([...found.min]).toEqual([-1, -0.5]);
  for (const [code, rate] of [
    [1, "24"],
    [2, "25"],
    [3, "29.97"],
    [4, "30"],
  ] as const) {
    expect(decodeAnalysis(withHint(0, 5n, code, 29_970)).ltcHint?.rate).toBe(rate);
  }
  // A rate Cuebo does not offer: no rate, and the measured speed is kept.
  const other = decodeAnalysis(withHint(2, 0n, 0, 23_976));
  expect(other.ltcHint).toEqual({ channel: 2, frame: 0, rate: null, measuredFps: 23.976 });
});

test("no hint is 0xFFFF, and bytes from an older shell have no tail", () => {
  expect(decodeAnalysis(withHint(0xffff, 0n, 0, 0)).ltcHint).toBeNull();
  expect(decodeAnalysis(analysisBytes([-1], [1])).ltcHint).toBeNull();
  // A tail of any other length is not what the shell writes.
  const whole = new Uint8Array(analysisBytes([-1], [1]));
  const short = new Uint8Array(whole.length + 7);
  short.set(whole);
  expect(() => decodeAnalysis(short.buffer)).toThrow();
});

test("the stamp of the file read follows the hint", () => {
  const stamped = (text: string) => {
    const base = new Uint8Array(withHint(1, 90_000n, 2, 25_000));
    const out = new Uint8Array(base.length + text.length);
    out.set(base);
    out.set(new TextEncoder().encode(text), base.length);
    return out.buffer;
  };
  const read = decodeAnalysis(stamped("120@1766550000123456789"));
  expect(read.stamp).toBe("120@1766550000123456789");
  expect(read.ltcHint?.frame).toBe(90_000);
  expect(decodeAnalysis(stamped("7@-1")).stamp).toBe("7@-1");
  expect(decodeAnalysis(stamped("")).stamp).toBeNull();
  expect(() => decodeAnalysis(stamped("120"))).toThrow();
});

test("aborting analyzeMedia cancels that analysis in the shell, and each has its own id", async () => {
  const backend = new TauriBackend();
  let fail: (error: unknown) => void = () => {};
  vi.mocked(invoke).mockImplementationOnce(
    () =>
      new Promise((_, reject) => {
        fail = reject;
      }),
  );
  const stop = new AbortController();
  const reading = backend.analyzeMedia("/music/a.wav", [], stop.signal);
  const { analysisId } = (vi.mocked(invoke).mock.lastCall?.[1] ?? {}) as { analysisId: number };
  vi.mocked(invoke).mockResolvedValueOnce(undefined);
  stop.abort();
  expect(invoke).toHaveBeenLastCalledWith("media_analyze_cancel", { analysisId });
  fail({ code: "cancelled", message: "cancelled" });
  await expect(reading).rejects.toMatchObject({ code: "cancelled" });

  vi.mocked(invoke).mockResolvedValueOnce(analysisBytes([-1], [1]));
  await backend.analyzeMedia("/music/b.wav");
  const next = (vi.mocked(invoke).mock.lastCall?.[1] ?? {}) as { analysisId: number };
  expect(next.analysisId).not.toBe(analysisId);
  const calls = vi.mocked(invoke).mock.calls.length;
  await expect(backend.analyzeMedia("/music/c.wav", [], stop.signal)).rejects.toMatchObject({
    code: "cancelled",
  });
  expect(vi.mocked(invoke).mock.calls.length).toBe(calls);
});

test("aborting scanLtc cancels that scan in the shell", async () => {
  const backend = new TauriBackend();
  let fail: (error: unknown) => void = () => {};
  vi.mocked(invoke).mockImplementationOnce(
    () =>
      new Promise((_, reject) => {
        fail = reject;
      }),
  );
  const stop = new AbortController();
  const scanning = backend.scanLtc("/music/a.wav", stop.signal);
  const [, args] = vi.mocked(invoke).mock.lastCall ?? [];
  const { scanId } = args as { scanId: number };
  vi.mocked(invoke).mockResolvedValueOnce(undefined);
  stop.abort();
  expect(invoke).toHaveBeenLastCalledWith("media_scan_ltc_cancel", { scanId });
  fail({ code: "cancelled", message: "cancelled" });
  await expect(scanning).rejects.toMatchObject({ code: "cancelled" });

  const other = await Promise.allSettled([backend.scanLtc("/music/b.wav", stop.signal)]);
  expect(other[0]).toMatchObject({ status: "rejected", reason: { code: "cancelled" } });
  expect(vi.mocked(invoke).mock.lastCall?.[0]).toBe("media_scan_ltc_cancel");
});

test("analyzeMedia sends the channels to leave out, and scanLtc asks media_scan_ltc", async () => {
  const backend = new TauriBackend();
  vi.mocked(invoke).mockResolvedValueOnce(analysisBytes([-1], [1]));
  await backend.analyzeMedia("/music/a.wav", [2, 1]);
  expect(invoke).toHaveBeenLastCalledWith("media_analyze", {
    path: "/music/a.wav",
    excludeChannels: [2, 1],
    analysisId: expect.any(Number),
  });

  vi.mocked(invoke).mockResolvedValueOnce({
    sampleRate: 48000,
    channels: 2,
    complete: true,
    found: [
      {
        channel: 1,
        rate: "25",
        measuredFps: 25,
        dropFrame: false,
        frames: 750,
        truncated: false,
        runs: [{ startSample: 0, timecode: "01:00:00:00", frames: 750 }],
        suggestion: { offsetFrames: 90_000, phaseSamples: 0, consistent: true, jumps: [] },
      },
      {
        channel: 3,
        rate: null,
        measuredFps: 23.976,
        dropFrame: false,
        frames: 100,
        truncated: false,
        runs: [],
        suggestion: null,
      },
    ],
  });
  const report = await backend.scanLtc("/music/a.wav");
  expect(invoke).toHaveBeenLastCalledWith("media_scan_ltc", {
    path: "/music/a.wav",
    scanId: expect.any(Number),
  });
  expect(report.found[0]?.suggestion?.offsetFrames).toBe(90_000);
  expect(report.found[1]).toMatchObject({ rate: null, suggestion: null });

  vi.mocked(invoke).mockResolvedValueOnce({ nonsense: true });
  await expect(backend.scanLtc("/music/a.wav")).rejects.toMatchObject({ code: "decode" });
});

test("readWindow reads the shell's samples, and aborting it cancels that read", async () => {
  const backend = new TauriBackend();
  vi.mocked(invoke).mockResolvedValueOnce(new Uint8Array(Float32Array.of(0.5, -0.25).buffer));
  const samples = await backend.readWindow("/music/a.wav", [1], 9_000, 2);
  expect(invoke).toHaveBeenLastCalledWith("media_window", {
    path: "/music/a.wav",
    excludeChannels: [1],
    startFrame: 9_000,
    frames: 2,
    windowId: expect.any(Number),
  });
  expect([...samples]).toEqual([0.5, -0.25]);

  vi.mocked(invoke).mockResolvedValueOnce(new Uint8Array(6));
  await expect(backend.readWindow("/music/a.wav", [], 0, 2)).rejects.toMatchObject({
    code: "decode",
  });

  let fail: (error: unknown) => void = () => {};
  vi.mocked(invoke).mockImplementationOnce(
    () =>
      new Promise((_, reject) => {
        fail = reject;
      }),
  );
  const stop = new AbortController();
  const reading = backend.readWindow("/music/a.wav", [], 0, 2, stop.signal);
  const { windowId } = (vi.mocked(invoke).mock.lastCall?.[1] ?? {}) as { windowId: number };
  vi.mocked(invoke).mockResolvedValueOnce(undefined);
  stop.abort();
  expect(invoke).toHaveBeenLastCalledWith("media_window_cancel", { windowId });
  fail({ code: "cancelled", message: "cancelled" });
  await expect(reading).rejects.toMatchObject({ code: "cancelled" });
  await expect(backend.readWindow("/music/a.wav", [], 0, 2, stop.signal)).rejects.toMatchObject({
    code: "cancelled",
  });
});

test("asks for input devices and MIDI input ports, and tells the engine to stop chasing", async () => {
  const audio = audioPort();
  const inputs = [{ name: "Interface", channels: 4 }];
  vi.mocked(invoke).mockClear().mockResolvedValueOnce(inputs);
  expect(await audio.inputDevices()).toBe(inputs);
  expect(invoke).toHaveBeenLastCalledWith("audio_input_devices", undefined);
  vi.mocked(invoke).mockResolvedValueOnce(["IAC Bus 1"]);
  expect(await audio.midiInputPorts()).toEqual(["IAC Bus 1"]);
  expect(invoke).toHaveBeenLastCalledWith("midi_input_ports", undefined);
  vi.mocked(invoke).mockResolvedValue(null);
  audio.stopChasing();
  expect(invoke).toHaveBeenLastCalledWith("engine_stop_chasing", {});
});

test("the timecode-in status and the driver pass through to the handlers", () => {
  const audio = audioPort();
  const onState = vi.fn();
  const onStatus = vi.fn();
  audio.onTransport(onState);
  audio.onStatus(onStatus);
  const state: EngineTransportState = {
    seq: 4,
    status: "playing",
    trackId: "t1",
    positionSamples: 2400,
    sampleRate: 48000,
    driver: "chase",
    loop: null,
    heardAtMs: null,
  };
  events.handlers.get("transport://state")?.({ payload: state });
  expect(onState).toHaveBeenCalledWith(state);
  const status = {
    timecodeIn: {
      state: "locked",
      rate: "25",
      timecode: "01:00:00:00",
      problem: null,
      otherTrackId: null,
    },
  };
  events.handlers.get("engine://status")?.({ payload: status });
  expect(onStatus).toHaveBeenCalledWith(status);
});

test("settings travel with the timecodeIn section and old files get its defaults", async () => {
  const backend = new TauriBackend();
  vi.mocked(invoke).mockClear().mockResolvedValue(null);
  await backend.saveSettings(DEFAULT_SETTINGS);
  const sent = vi.mocked(invoke).mock.calls.at(-1)?.[1] as { settings: typeof DEFAULT_SETTINGS };
  expect(sent.settings.timecodeIn).toEqual({
    source: "disabled",
    mode: "follow",
    ltc: { device: null, channel: 0 },
    mtc: { port: null },
    artnet: { interface: null, stream: null },
    offsetFrames: 0,
    freewheelFrames: 10,
  });
  const { timecodeIn: _left, ...old } = structuredClone(DEFAULT_SETTINGS);
  vi.mocked(invoke).mockResolvedValueOnce(old);
  expect((await backend.loadSettings()).timecodeIn).toEqual(DEFAULT_SETTINGS.timecodeIn);
});

test("the settings of a shell that knows no LTC slots get two that are off", async () => {
  const backend = new TauriBackend();
  const { ltcSlots: _slots, ...output } = structuredClone(DEFAULT_SETTINGS.audioOutput);
  const old = { ...structuredClone(DEFAULT_SETTINGS), audioOutput: { ...output, volumeDb: -6 } };
  vi.mocked(invoke).mockClear().mockResolvedValueOnce(old);
  const loaded = await backend.loadSettings();
  expect(loaded.audioOutput.ltcSlots).toEqual(DEFAULT_SETTINGS.audioOutput.ltcSlots);
  expect(loaded.audioOutput.volumeDb).toBe(-6);
});

test("the settings of a shell that knows no cache cap get 20 GB, and a cap it sent is kept", async () => {
  const backend = new TauriBackend();
  const { cacheCapGb: _cap, ...output } = structuredClone(DEFAULT_SETTINGS.audioOutput);
  const old = { ...structuredClone(DEFAULT_SETTINGS), audioOutput: { ...output, volumeDb: -6 } };
  vi.mocked(invoke).mockClear().mockResolvedValueOnce(old);
  const loaded = await backend.loadSettings();
  expect(loaded.audioOutput.cacheCapGb).toBe(20);
  expect(loaded.audioOutput.volumeDb).toBe(-6);
  const kept = structuredClone(DEFAULT_SETTINGS);
  kept.audioOutput.cacheCapGb = 64;
  vi.mocked(invoke).mockResolvedValueOnce(kept);
  expect((await backend.loadSettings()).audioOutput.cacheCapGb).toBe(64);
});

test("a damaged LTC slot is read as its default, and the other slot is kept", async () => {
  const backend = new TauriBackend();
  const settings = structuredClone(DEFAULT_SETTINGS);
  // As a shell from before music on the slots sends them.
  (settings.audioOutput as { ltcSlots: unknown }).ltcSlots = [
    { enabled: true, device: "A", delayMs: 900 },
    { enabled: true, device: "B", delayMs: 4 },
    { enabled: true, device: "C", delayMs: 4 },
  ];
  vi.mocked(invoke).mockClear().mockResolvedValueOnce(settings);
  expect((await backend.loadSettings()).audioOutput.ltcSlots).toEqual([
    { enabled: true, device: "A", delayMs: 0, music: false },
    { enabled: true, device: "B", delayMs: 4, music: false },
  ]);
});

test("a slot that plays music is read back as it was saved", async () => {
  const backend = new TauriBackend();
  const settings = structuredClone(DEFAULT_SETTINGS);
  const music = { enabled: true, device: "A", delayMs: 4, music: true };
  settings.audioOutput.ltcSlots = [music, { ...music, device: "B", music: false }];
  vi.mocked(invoke).mockClear().mockResolvedValueOnce(structuredClone(settings));
  expect((await backend.loadSettings()).audioOutput.ltcSlots).toEqual(
    settings.audioOutput.ltcSlots,
  );
});

test("sets and clears the loop, and hears the shell refuse one", async () => {
  const audio = audioPort();
  vi.mocked(invoke).mockClear().mockResolvedValueOnce(null);
  const range = { trackId: "t1", startSeconds: 1.5, endSeconds: 4 };
  await audio.setLoop(range);
  expect(invoke).toHaveBeenLastCalledWith("engine_set_loop", { range });
  vi.mocked(invoke).mockResolvedValueOnce(null);
  await audio.setLoop(null);
  expect(invoke).toHaveBeenLastCalledWith("engine_set_loop", { range: null });
  vi.mocked(invoke).mockRejectedValueOnce({ code: "invalid", message: "no such track" });
  await expect(audio.setLoop({ ...range, trackId: "gone" })).rejects.toMatchObject({
    code: "invalid",
  });
});

test("hands the loop state to the shell", async () => {
  const audio = audioPort();
  vi.mocked(invoke).mockClear().mockResolvedValueOnce(null);
  const state = { on: true, startSeconds: 1.5, endSeconds: 4 };
  await audio.sendLoopState(state);
  expect(invoke).toHaveBeenLastCalledWith("osc_send_loop_state", { state });
  const status = { playing: true, volume: 128, chasing: false };
  await audio.sendStatus(status);
  expect(invoke).toHaveBeenLastCalledWith("osc_send_status", { status });
});

test("sends the messages of a track and hears the commands that come in over OSC", async () => {
  const audio = audioPort();
  const messages = [{ sample: 48000, dest: 0, text: "/cue/1/start" }];
  vi.mocked(invoke).mockClear().mockResolvedValueOnce({ refused: 1 });
  expect(await audio.setOscEvents("t1", messages)).toEqual({ refused: 1 });
  expect(invoke).toHaveBeenLastCalledWith("osc_set_events", {
    trackId: "t1",
    events: messages,
  });

  const heard = vi.fn();
  audio.onOscCommand(heard);
  expect(listen).toHaveBeenCalledWith("osc://command", expect.any(Function));
  const command = { command: "cueGoto", cue: "12" };
  events.handlers.get("osc://command")?.({ payload: command });
  expect(heard).toHaveBeenCalledWith(command);
});

test("the settings of a shell that knows no OSC get the defaults of it", async () => {
  const backend = new TauriBackend();
  const { osc: _osc, ...old } = structuredClone(DEFAULT_SETTINGS);
  vi.mocked(invoke).mockClear().mockResolvedValueOnce(old);
  expect((await backend.loadSettings()).osc).toEqual({
    send: false,
    muted: false,
    sendState: false,
    destinations: [],
    listen: { enabled: false, interface: null, port: 8000, allowed: [] },
  });
  vi.mocked(invoke).mockResolvedValue(null);
  await backend.saveSettings(DEFAULT_SETTINGS);
  const sent = vi.mocked(invoke).mock.calls.at(-1)?.[1] as { settings: typeof DEFAULT_SETTINGS };
  expect(sent.settings.osc.listen.port).toBe(8000);
});

test("settings from a shell that does not know the OSC columns get them, hidden, after the others", async () => {
  const backend = new TauriBackend();
  const old = structuredClone(DEFAULT_SETTINGS);
  old.cues.columns = [
    { id: "note", shown: true },
    { id: "number", shown: false },
    { id: "fade", shown: true },
    { id: "trigger", shown: true },
  ];
  vi.mocked(invoke).mockClear().mockResolvedValueOnce(old);
  const loaded = await backend.loadSettings();
  expect(loaded.cues.columns).toEqual([
    { id: "note", shown: true },
    { id: "number", shown: false },
    { id: "fade", shown: true },
    { id: "trigger", shown: true },
    { id: "osc", shown: false },
    { id: "command", shown: false },
  ]);
  // One that has them is left as it is.
  const whole = structuredClone(DEFAULT_SETTINGS);
  vi.mocked(invoke).mockResolvedValueOnce(whole);
  expect(await backend.loadSettings()).toBe(whole);
});

test("the settings of a shell that knows no Eos address get an empty one on port 3037", async () => {
  const backend = new TauriBackend();
  const { exchange: _exchange, ...old } = structuredClone(DEFAULT_SETTINGS);
  vi.mocked(invoke).mockClear().mockResolvedValueOnce(old);
  expect((await backend.loadSettings()).exchange).toEqual({ eos: { host: "", port: 3037 } });
});
