import { Channel, type InvokeArgs, type InvokeOptions, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { open, save } from "@tauri-apps/plugin-dialog";
import i18n from "i18next";
import {
  AUDIO_EXTENSIONS,
  type AudioDevice,
  type AudioExportDone,
  type AudioExportRequest,
  type AudioInputDevice,
  type AudioPort,
  type Backend,
  type BackendError,
  type BackendErrorCode,
  type CacheCleared,
  DEFAULT_SETTINGS,
  type EngineStatus,
  type EosMessage,
  type EosReport,
  fileNameOf,
  type LtcHint,
  type LtcReport,
  type MediaAnalysis,
  type MenuCheck,
  type MenuKey,
  type NetworkInterface,
  normalizeCacheCapGb,
  normalizeLtcSlots,
  normalizeVideoSettings,
  type OpenedProject,
  type ProjectDocument,
  type ProjectsToOpen,
  SEMICOLON_REFUSED,
  type Settings,
  SLOT_EXTENSIONS,
  type SlotLevels,
  type Table,
  type TableWriteOptions,
  type TemplateType,
  type VideoSlot,
} from "./port";

const CODES: readonly BackendErrorCode[] = [
  "io",
  "notAProject",
  "newerVersion",
  "invalid",
  "unsupportedMedia",
  "decode",
  "noAudio",
  "cancelled",
  "exists",
  "invalidName",
  "notATemplate",
  "tooLarge",
  "notText",
  "busy",
  "notFound",
  "unreachable",
  "notLive",
  "noReply",
];

function toBackendError(reason: unknown): BackendError {
  if (typeof reason === "object" && reason !== null && "message" in reason) {
    const code = "code" in reason ? (reason.code as BackendErrorCode) : "io";
    return { code: CODES.includes(code) ? code : "io", message: String(reason.message) };
  }
  return { code: "io", message: String(reason) };
}

const cancelled: BackendError = { code: "cancelled", message: "cancelled" };

async function call<T>(command: string, args?: InvokeArgs, options?: InvokeOptions): Promise<T> {
  try {
    return await (options ? invoke<T>(command, args, options) : invoke<T>(command, args));
  } catch (reason) {
    throw toBackendError(reason);
  }
}

// As bytes, a project skips Tauri's JSON replacer, which runs on every key on this thread, and
// the shell's parse into a Value on its main thread. Header values must be ASCII on every OS.
async function sendProject<T>(
  command: string,
  project: ProjectDocument,
  headers: Record<string, string>,
): Promise<T> {
  let body: Uint8Array;
  let encoded: Record<string, string>;
  try {
    encoded = Object.fromEntries(
      Object.entries(headers).map(([name, value]) => [name, encodeURIComponent(value)]),
    );
    body = new TextEncoder().encode(JSON.stringify(project));
  } catch (reason) {
    throw toBackendError(reason);
  }
  return call<T>(command, body, { headers: encoded });
}

const HEADER_BYTES = 24;

/**
 * The layout written by `media_analyze`, little-endian: u32 sample rate, u32 channels,
 * u64 frames, u32 frames per bucket, u32 bucket count, then the minima, then the maxima. Then
 * the LTC hint and, as text to the end, the stamp of the file.
 */
export function decodeAnalysis(buffer: ArrayBuffer): MediaAnalysis {
  const malformed: BackendError = { code: "decode", message: "malformed waveform data" };
  if (buffer.byteLength < HEADER_BYTES) throw malformed;
  const view = new DataView(buffer);
  const buckets = view.getUint32(20, true);
  const wave = HEADER_BYTES + buckets * 8;
  // An older shell stops after the waveform.
  const hinted = buffer.byteLength !== wave;
  if (buffer.byteLength < wave || (hinted && buffer.byteLength < wave + HINT_BYTES)) {
    throw malformed;
  }
  const stamp = hinted ? new TextDecoder().decode(new Uint8Array(buffer, wave + HINT_BYTES)) : "";
  if (stamp !== "" && !/^\d+@-?\d+$/.test(stamp)) throw malformed;
  return {
    sampleRate: view.getUint32(0, true),
    channels: view.getUint32(4, true),
    frames: Number(view.getBigUint64(8, true)),
    framesPerBucket: view.getUint32(16, true),
    // Read in place: every platform Cuebo runs on is little-endian.
    min: new Float32Array(buffer, HEADER_BYTES, buckets),
    max: new Float32Array(buffer, HEADER_BYTES + buckets * 4, buckets),
    ltcHint: hinted ? decodeHint(view, wave) : null,
    stamp: stamp || null,
  };
}

const HINT_BYTES = 15;
const NO_CHANNEL = 0xffff;
const HINT_RATES = [null, "24", "25", "29.97", "30"] as const;

/** u16 channel (0xFFFF for none), u64 frame, u8 rate, u32 speed in 1/1000 frame per second. */
function decodeHint(view: DataView, at: number): LtcHint | null {
  const channel = view.getUint16(at, true);
  if (channel === NO_CHANNEL) return null;
  return {
    channel,
    frame: Number(view.getBigUint64(at + 2, true)),
    rate: HINT_RATES[view.getUint8(at + 10)] ?? null,
    measuredFps: view.getUint32(at + 11, true) / 1000,
  };
}

/** The shell's scan result; a reply of another shape is an error, not a crash later. */
export function decodeLtcReport(raw: unknown): LtcReport {
  const bad: BackendError = { code: "decode", message: "malformed LTC report" };
  if (typeof raw !== "object" || raw === null) throw bad;
  const report = raw as Partial<LtcReport>;
  if (typeof report.sampleRate !== "number" || !Array.isArray(report.found)) throw bad;
  return {
    sampleRate: report.sampleRate,
    channels: report.channels ?? 0,
    complete: report.complete ?? false,
    found: report.found.map((one) => ({
      ...one,
      rate: one.rate ?? null,
      suggestion: one.suggestion ?? null,
    })),
  };
}

function asBuffer(bytes: unknown): ArrayBuffer {
  if (bytes instanceof ArrayBuffer) return bytes;
  if (ArrayBuffer.isView(bytes)) {
    return bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength) as ArrayBuffer;
  }
  if (Array.isArray(bytes)) return new Uint8Array(bytes).buffer;
  return new ArrayBuffer(0);
}

interface Queued {
  command: string;
  args: Record<string, unknown>;
  after?: Promise<unknown> | undefined;
  resolve(answer: unknown): void;
  reject(reason: unknown): void;
}

type Queue = (
  command: string,
  args: Record<string, unknown>,
  after?: Promise<unknown>,
) => Promise<unknown>;

// Each says the whole of it, so one not sent yet is of no use once a newer one follows.
const LATEST_ONLY = ["transport_seek", "engine_levels", "engine_set_slot_mix"];

// Not past any other command: a play goes from the seek before it.
function dropSuperseded(queued: Queued[], command: string, args: Record<string, unknown>) {
  if (!LATEST_ONLY.includes(command)) return;
  for (let at = queued.length - 1; at >= 0; at--) {
    const older = queued[at];
    if (!older || !LATEST_ONLY.includes(older.command)) return;
    if (older.command === command && older.args.trackId === args.trackId) {
      queued.splice(at, 1);
      older.resolve(undefined);
      return;
    }
  }
}

// Each invoke is a request of its own, and nothing keeps two in order: a play that overtakes the
// pause before it leaves Cuebo paused. So one goes only once the shell has answered the last.
function createQueue(): Queue {
  const queued: Queued[] = [];
  let sending = false;
  const sendQueued = async () => {
    if (sending) return;
    sending = true;
    for (let next = queued.shift(); next; next = queued.shift()) {
      if (next.after) await next.after.catch(() => {});
      try {
        next.resolve(await invoke(next.command, next.args));
      } catch (reason) {
        next.reject(reason);
      }
    }
    sending = false;
  };
  return (command, args, after) =>
    new Promise((resolve, reject) => {
      dropSuperseded(queued, command, args);
      queued.push({ command, args, after, resolve, reject });
      void sendQueued();
    });
}

const inOrder = createQueue();
// Apart: a pause must not wait for the messages of a long track, nor those for a state.
const messagesInOrder = createQueue();
const statesInOrder = createQueue();
// A cue at the start of a track can be lost when its message reaches the shell after the play.
let lastMessages: Promise<unknown> | undefined;

// Not awaited: a late or failed transport command must not hold up or break the interface.
function send(
  command: string,
  args: Record<string, unknown>,
  after?: Promise<unknown>,
): Promise<void> {
  return inOrder(command, args, after).then(
    () => {},
    (reason) => console.error(command, reason),
  );
}

// The last command that ends a chase. A save that turns Chase on must not overtake it.
let endsChase: Promise<void> = Promise.resolve();

async function callIn<T>(queue: Queue, command: string, args: Record<string, unknown>): Promise<T> {
  try {
    return (await queue(command, args)) as T;
  } catch (reason) {
    throw toBackendError(reason);
  }
}

const callInOrder = (command: string, args: Record<string, unknown>) =>
  callIn<void>(inOrder, command, args);

const callState = (command: string, args: Record<string, unknown>) =>
  callIn<void>(statesInOrder, command, args);

function callMessages<T>(command: string, args: Record<string, unknown>): Promise<T> {
  const told = callIn<T>(messagesInOrder, command, args);
  lastMessages = told;
  return told;
}

function ask<T>(command: string): Promise<T> {
  return call<T>(command);
}

function subscribe<T>(event: string, handler: (payload: T) => void): () => void {
  let stopped = false;
  const listening = listen<T>(event, ({ payload }) => {
    if (!stopped) handler(payload);
  });
  listening.catch((reason) => console.error(event, reason));
  return () => {
    stopped = true;
    void listening.then((unlisten) => unlisten()).catch(() => {});
  };
}

/** The playback engine in the shell, by the command and event names it registers. */
const engine: AudioPort = {
  devices: () => ask<AudioDevice[]>("audio_devices"),
  midiPorts: () => ask<string[]>("midi_ports"),
  inputDevices: () => ask<AudioInputDevice[]>("audio_input_devices"),
  midiInputPorts: () => ask<string[]>("midi_input_ports"),
  networkInterfaces: () => ask<NetworkInterface[]>("network_interfaces"),
  status: () => ask<EngineStatus>("engine_status"),
  onStatus: (handler) => subscribe("engine://status", handler),
  onTransport: (handler) => subscribe("transport://state", handler),
  load: (seq, track, next) =>
    send("transport_load", {
      seq,
      track,
      next: next?.next ?? null,
      endAction: next?.endAction ?? null,
    }),
  edit: (seq, track, next, resume) =>
    send("transport_edit", {
      seq,
      track,
      next: next?.next ?? null,
      endAction: next?.endAction ?? null,
      resume: resume ?? null,
    }),
  play: (seq) => {
    endsChase = send("transport_play", { seq }, lastMessages);
  },
  pause: (seq) => {
    endsChase = send("transport_pause", { seq });
  },
  seek: (seq, positionSamples) => {
    endsChase = send("transport_seek", { seq, positionSamples });
  },
  setReturnToStart: (seq, enabled) => send("transport_return_to_start", { seq, enabled }),
  setLevels: (levels) => send("engine_levels", { levels }),
  setNext: (next, endAction) => send("transport_set_next", { next, endAction }),
  stopChasing: () => {
    endsChase = send("engine_stop_chasing", {});
  },
  setOscEvents: (trackId, events) =>
    callMessages<{ refused: number }>("osc_set_events", { trackId, events }),
  onOscCommand: (handler) => subscribe("osc://command", handler),
  setTracks: (tracks) => send("engine_set_tracks", { tracks }),
  setLoop: (range) => callInOrder("engine_set_loop", { range }),
  sendLoopState: (state) => callState("osc_send_loop_state", { state }),
  sendStatus: (status) => callState("osc_send_status", { status }),
  watchMeters: (on) => call<void>("meter_watch", { on }),
  onMeters: (handler) =>
    subscribe<{ slots: SlotLevels[] }>("meter://levels", ({ slots }) => handler(slots)),
  clearCache: () => call<CacheCleared>("engine_clear_cache", {}),
  setSlotMix: (trackId, mix) => callInOrder("engine_set_slot_mix", { trackId, mix }),
};

const projectFilter = () => [{ name: i18n.t("dialogs.projectFilter"), extensions: ["cuebo"] }];

/** Talks to the desktop shell: files, dialogs and the window. */
export class TauriBackend implements Backend {
  private lastScan = 0;
  private lastAnalysis = 0;
  private lastWindow = 0;

  readonly audio: AudioPort = engine;

  openProject(path: string): Promise<OpenedProject> {
    return call("project_open", { path });
  }

  saveProject(
    path: string,
    project: ProjectDocument,
    mode: "replace" | "create" = "replace",
    expectedStamp?: string,
  ): Promise<string | null> {
    const expected: Record<string, string> =
      expectedStamp === undefined ? {} : { "Cuebo-Expected-Stamp": expectedStamp };
    return sendProject("project_save", project, {
      "Cuebo-Path": path,
      "Cuebo-Create-New": String(mode === "create"),
      ...expected,
    });
  }

  backupProject(
    name: string,
    stamp: string,
    project: ProjectDocument,
    path: string | null,
  ): Promise<string> {
    const key: Record<string, string> = path === null ? {} : { "Cuebo-Key": path };
    return sendProject("project_backup", project, {
      "Cuebo-Name": name,
      ...key,
      "Cuebo-Stamp": stamp,
    });
  }

  backupFolder(): Promise<string> {
    return call("backup_folder");
  }

  readTable(path: string): Promise<Table> {
    return call("table_read", { path });
  }

  readText(path: string): Promise<string> {
    return call("text_read", { path });
  }

  async writeTable(
    path: string,
    table: Table,
    mode: "replace" | "create",
    options?: TableWriteOptions,
  ): Promise<void> {
    if (table.delimiter === "semicolon") throw SEMICOLON_REFUSED;
    const bom = options?.bom ?? table.delimiter === "comma";
    await call("table_write", { path, table, bom, createNew: mode === "create" });
  }

  async writeText(path: string, text: string, mode: "replace" | "create"): Promise<void> {
    await call("text_write", { path, text, createNew: mode === "create" });
  }

  listTemplates(): Promise<string[]> {
    return call("templates_list");
  }

  loadTemplate(name: string): Promise<TemplateType[]> {
    return call("template_load", { name });
  }

  async saveTemplate(
    name: string,
    types: TemplateType[],
    mode: "replace" | "create",
  ): Promise<void> {
    await call("template_save", { name, types, createNew: mode === "create" });
  }

  async analyzeMedia(
    path: string,
    excludeChannels: number[] = [],
    signal?: AbortSignal,
  ): Promise<MediaAnalysis> {
    this.lastAnalysis += 1;
    const analysisId = this.lastAnalysis;
    const stop = () => {
      call("media_analyze_cancel", { analysisId }).catch(() => {});
    };
    if (signal?.aborted) throw cancelled;
    signal?.addEventListener("abort", stop, { once: true });
    try {
      const bytes = await call("media_analyze", { path, excludeChannels, analysisId });
      return decodeAnalysis(asBuffer(bytes));
    } finally {
      signal?.removeEventListener("abort", stop);
    }
  }

  async scanLtc(path: string, signal?: AbortSignal): Promise<LtcReport> {
    this.lastScan += 1;
    const scanId = this.lastScan;
    const stop = () => {
      call("media_scan_ltc_cancel", { scanId }).catch(() => {});
    };
    if (signal?.aborted) throw cancelled;
    signal?.addEventListener("abort", stop, { once: true });
    try {
      return decodeLtcReport(await call("media_scan_ltc", { path, scanId }));
    } finally {
      signal?.removeEventListener("abort", stop);
    }
  }

  async readWindow(
    path: string,
    excludeChannels: number[],
    startFrame: number,
    frames: number,
    signal?: AbortSignal,
  ): Promise<Float32Array> {
    this.lastWindow += 1;
    const windowId = this.lastWindow;
    const stop = () => {
      call("media_window_cancel", { windowId }).catch(() => {});
    };
    if (signal?.aborted) throw cancelled;
    signal?.addEventListener("abort", stop, { once: true });
    try {
      const bytes = asBuffer(
        await call("media_window", { path, excludeChannels, startFrame, frames, windowId }),
      );
      if (bytes.byteLength % 4 !== 0) throw { code: "decode", message: "malformed samples" };
      return new Float32Array(bytes);
    } finally {
      signal?.removeEventListener("abort", stop);
    }
  }

  async loadSettings(): Promise<Settings> {
    const settings = await call<Settings>("settings_load");
    // A shell that does not know timecode in, OSC, the Eos address, the LTC slots or the cache cap
    // yet sends no part for them.
    // Nor does it know the columns OSC and COMMAND: they come after the others, hidden.
    const slots = normalizeLtcSlots(settings.audioOutput?.ltcSlots);
    const sameSlots = JSON.stringify(slots) === JSON.stringify(settings.audioOutput?.ltcSlots);
    const cacheCapGb = normalizeCacheCapGb(settings.audioOutput?.cacheCapGb);
    const sameCap = cacheCapGb === settings.audioOutput?.cacheCapGb;
    const video = normalizeVideoSettings(settings.video);
    const sameVideo = JSON.stringify(video) === JSON.stringify(settings.video);
    const have = new Set(settings.cues.columns.map((column) => column.id));
    const missing = DEFAULT_SETTINGS.cues.columns.filter((column) => !have.has(column.id));
    const same = sameSlots && sameCap && sameVideo && missing.length === 0;
    if (settings.timecodeIn && settings.osc && settings.exchange && same) {
      return settings;
    }
    return {
      ...settings,
      video,
      audioOutput: { ...settings.audioOutput, ltcSlots: slots, cacheCapGb },
      timecodeIn: settings.timecodeIn ?? structuredClone(DEFAULT_SETTINGS.timecodeIn),
      osc: settings.osc ?? structuredClone(DEFAULT_SETTINGS.osc),
      exchange: settings.exchange ?? structuredClone(DEFAULT_SETTINGS.exchange),
      cues: { ...settings.cues, columns: [...settings.cues.columns, ...structuredClone(missing)] },
    };
  }

  async saveSettings(settings: Settings): Promise<void> {
    if (settings.timecodeIn.mode === "chase") await endsChase;
    await call("settings_save", { settings });
  }

  pickProjectToOpen(): Promise<string | null> {
    return open({ multiple: false, filters: projectFilter() });
  }

  pickProjectSavePath(suggestedName: string): Promise<string | null> {
    return save({ defaultPath: suggestedName, filters: projectFilter() });
  }

  async pickMediaFiles(): Promise<string[]> {
    const picked = await open({
      multiple: true,
      filters: [{ name: i18n.t("dialogs.audioFilter"), extensions: [...AUDIO_EXTENSIONS] }],
    });
    return picked ?? [];
  }

  pickSlotFile(): Promise<string | null> {
    return open({
      multiple: false,
      filters: [{ name: i18n.t("dialogs.slotFilter"), extensions: [...SLOT_EXTENSIONS] }],
    });
  }

  pickTableToImport(): Promise<string | null> {
    return open({
      multiple: false,
      filters: [
        { name: i18n.t("dialogs.tableFilter"), extensions: ["csv", "tsv", "tab", "txt", "xml"] },
      ],
    });
  }

  pickTableSavePath(suggestedName: string, format: "csv" | "tab" | "html"): Promise<string | null> {
    const filter =
      format === "csv"
        ? { name: i18n.t("dialogs.csvFilter"), extensions: ["csv"] }
        : format === "html"
          ? { name: i18n.t("dialogs.htmlFilter"), extensions: ["html", "htm"] }
          : { name: i18n.t("dialogs.tabFilter"), extensions: ["tsv", "tab", "txt"] };
    return save({ defaultPath: suggestedName, filters: [filter] });
  }

  pickFolder(defaultPath?: string): Promise<string | null> {
    return open({ directory: true, multiple: false, defaultPath });
  }

  pickAudioSavePath(suggestedName: string): Promise<string | null> {
    return save({
      defaultPath: suggestedName,
      filters: [{ name: i18n.t("dialogs.wavFilter"), extensions: ["wav"] }],
    });
  }

  exportAudio(
    request: AudioExportRequest,
    onProgress: (fraction: number) => void,
  ): Promise<AudioExportDone> {
    const channel = new Channel<number>();
    channel.onmessage = onProgress;
    return call("audio_export", { request, onProgress: channel });
  }

  async cancelAudioExport(): Promise<void> {
    await call("audio_export_cancel", {});
  }

  eosSend(host: string, port: number, messages: EosMessage[]): Promise<EosReport> {
    return call("eos_send", { host, port, messages });
  }

  onFilesDropped(handler: (paths: string[]) => void): () => void {
    const listening = getCurrentWebview().onDragDropEvent((event) => {
      if (event.payload.type === "drop") handler(event.payload.paths);
    });
    return () => void listening.then((unlisten) => unlisten());
  }

  onProjectsToOpen(handler: (asked: ProjectsToOpen) => void): () => void {
    let stopped = false;
    const take = () => {
      if (stopped) return;
      call<ProjectsToOpen>("project_open_requested")
        .then((asked) => {
          if (!stopped && asked.paths.length + asked.unreadable.length > 0) handler(asked);
        })
        .catch((reason) => console.error("project_open_requested", reason));
    };
    // Taken once listening, so that a path asked for in between is not missed.
    const listening = listen("project://open-requested", take);
    listening.then(take, (reason) => console.error("project://open-requested", reason));
    return () => {
      stopped = true;
      void listening.then((unlisten) => unlisten()).catch(() => {});
    };
  }

  onMenuItem(handler: (id: string) => void): () => void {
    return subscribe<string>("menu://item", handler);
  }

  async setMenuAccelerators(items: readonly MenuKey[]): Promise<void> {
    await call("menu_set_accelerators", { items });
  }

  async setMenuChecked(items: readonly MenuCheck[]): Promise<void> {
    await call("menu_set_checked", { items });
  }

  async openLogFolder(): Promise<void> {
    await call("open_log_folder", {});
  }

  async logPageError(message: string, stack?: string): Promise<void> {
    await call("log_page_error", { message, stack: stack ?? null });
  }

  onCloseRequested(handler: () => Promise<boolean>): () => void {
    const listening = getCurrentWindow().onCloseRequested(async (event) => {
      if (!(await handler())) event.preventDefault();
    });
    return () => void listening.then((unlisten) => unlisten());
  }

  setWindowTitle(title: string): void {
    void getCurrentWindow().setTitle(title);
  }

  fileName(path: string): string {
    return fileNameOf(path);
  }

  serveVideo(trackId: string, slot: VideoSlot, path: string): Promise<string> {
    return call<string>("video_serve", { trackId, slot, path });
  }

  unserveVideo(trackId: string, slot: VideoSlot): Promise<void> {
    return call<void>("video_unserve", { trackId, slot });
  }

  clearVideos(): Promise<void> {
    return call<void>("video_clear");
  }
}
