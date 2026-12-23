import { tidyVisibility, withVisibilityFields } from "../document/visibility";
import { parseCell } from "../osc/syntax";
import { exactFps } from "../timecode/timecode";
import {
  type AudioDevice,
  type AudioExportDone,
  type AudioExportRequest,
  type AudioInputDevice,
  type AudioPort,
  type Backend,
  type BackendError,
  type CacheCleared,
  DEFAULT_SETTINGS,
  type EndOfTrack,
  type EngineLevels,
  type EngineStatus,
  type EngineTrack,
  type EngineTransportState,
  type EosMessage,
  type EosReport,
  fileNameOf,
  isVideoFile,
  joinPath,
  type LoopRange,
  LTC_SLOT_COUNT,
  type LtcHint,
  type LtcReport,
  type LtcSlotStatus,
  MAX_WINDOW_FRAMES,
  type MediaAnalysis,
  type MediaSlot,
  type MediaStatus,
  type MenuCheck,
  type MenuKey,
  type MusicSlotStatus,
  type NetworkInterface,
  type OpenedProject,
  type OscCommand,
  type OscEvent,
  type OscLoopState,
  type OscStatusState,
  type ProjectDocument,
  type ProjectsToOpen,
  SEMICOLON_REFUSED,
  type Settings,
  type SlotLevels,
  type SlotMix,
  type Table,
  type TableWriteOptions,
  type TemplateType,
  type TimecodeInStatus,
  type VideoSlot,
} from "./port";

const SLOTS: MediaSlot[] = ["main", "aux1", "aux2"];

const SYNTHETIC_RATE = 48000;
const SYNTHETIC_SECONDS = 60;
const BUCKET_FRAMES = 256;

const DEFAULT_BACKUP_FOLDER = "/memory/Backups";
const STAMP = /^\d{4}-\d{2}-\d{2} \d{2}\.\d{2}\.\d{2}$/;
const FORBIDDEN = /[/\\:*?"<>|\p{Cc}]/u;
const DEVICE = /^(con|prn|aux|nul|com[1-9]|lpt[1-9])$/i;

// The same rules as safe_file_stem in the project crate.
function nameError(name: string): BackendError | null {
  const edge = /^[\s.]|[\s.]$/;
  const bad =
    name.trim() === "" ||
    edge.test(name) ||
    FORBIDDEN.test(name) ||
    [...name].length > 80 ||
    DEVICE.test(name.split(".")[0] ?? name);
  return bad ? { code: "invalidName", message: "the name cannot be used as a file name" } : null;
}

function isError(value: unknown): value is BackendError {
  return typeof value === "object" && value !== null && "code" in value;
}

function hash(text: string): number {
  let h = 2166136261;
  for (let i = 0; i < text.length; i++) {
    h = Math.imul(h ^ text.charCodeAt(i), 16777619);
  }
  return h >>> 0;
}

function mulberry32(seed: number): () => number {
  let a = seed;
  return () => {
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

function syntheticAnalysis(path: string): MediaAnalysis {
  const random = mulberry32(hash(path));
  const frames = SYNTHETIC_RATE * SYNTHETIC_SECONDS;
  const buckets = Math.ceil(frames / BUCKET_FRAMES);
  const min = new Float32Array(buckets);
  const max = new Float32Array(buckets);
  const beat = 60 + Math.floor(random() * 80);
  const phase = random() * Math.PI * 2;
  for (let i = 0; i < buckets; i++) {
    const t = i / buckets;
    const swell = 0.35 + 0.3 * Math.sin(t * Math.PI * 6 + phase) ** 2;
    const pulse = 0.25 * Math.abs(Math.sin(t * Math.PI * beat));
    const level = Math.min(1, swell + pulse);
    max[i] = level * (0.6 + 0.4 * random());
    min[i] = -level * (0.6 + 0.4 * random());
  }
  return {
    sampleRate: SYNTHETIC_RATE,
    channels: 2,
    frames,
    framesPerBucket: BUCKET_FRAMES,
    min,
    max,
    ltcHint: null,
  };
}

// As the engine: a 24-bit WAV header and its 32-bit sizes.
function fitsInWav(frames: number, channels: number): boolean {
  return frames * channels * 3 + 68 <= 0xffff_ffff;
}

/** Stands in for the desktop shell in tests and when the UI runs in a plain browser. */
export class MemoryBackend implements Backend {
  readonly audio: AudioPort | null = null;
  title = "";
  private projects = new Map<string, ProjectDocument | BackendError>();
  private origins = new Map<string, string>();
  // As the shell's stamps: a new one each time a file is written, by Cuebo or by another program.
  private stamps = new Map<string, string>();
  private writes = 0;
  private backupList: {
    path: string;
    name: string;
    key: string | null;
    stamp: string;
    project: ProjectDocument;
  }[] = [];
  private saveFailure: BackendError | null = null;
  private media = new Map<string, MediaAnalysis | BackendError>();
  private ltcHints = new Map<string, LtcHint>();
  private ltcReports = new Map<string, LtcReport>();
  private samples = new Map<string, Float32Array>();
  private windowLog: [string, number[], number, number][] = [];
  private analysisLog: [string, number[]][] = [];
  private missingMedia = new Set<string>();
  private tables = new Map<string, Table | BackendError>();
  private boms = new Map<string, boolean>();
  private texts = new Map<string, string>();
  private templates = new Map<string, TemplateType[] | BackendError>();
  private settings: Settings = structuredClone(DEFAULT_SETTINGS);
  private picks: (string | string[] | null)[] = [];
  private dropHandlers = new Set<(paths: string[]) => void>();
  private closeHandlers = new Set<() => Promise<boolean>>();
  private openHandlers = new Set<(asked: ProjectsToOpen) => void>();
  private exportLog: AudioExportRequest[] = [];
  private audioFiles = new Set<string>();
  private exporting = false;
  private exportCancelled = false;
  private exportGate: Promise<void> | null = null;
  private analysisGate: Promise<void> | null = null;
  private readonly cancelLog: string[] = [];
  private exportEndGate: Promise<void> | null = null;
  private exportFailure: BackendError | null = null;
  private videos = new Map<string, string>();
  private videoVersion = 0;

  /** `backupOf` makes the file open as an automatic backup of that project. */
  seedProject(path: string, project: ProjectDocument, backupOf: string | null = null): void {
    this.projects.set(path, structuredClone(project));
    this.stamps.set(path, String(++this.writes));
    if (backupOf !== null) this.origins.set(path, backupOf);
  }

  /** What backupProject wrote, oldest first. */
  backups(): {
    path: string;
    name: string;
    key: string | null;
    stamp: string;
    project: ProjectDocument;
  }[] {
    return structuredClone(this.backupList);
  }

  seedProjectError(path: string, error: BackendError): void {
    this.projects.set(path, error);
  }

  failNextSave(error: BackendError): void {
    this.saveFailure = error;
  }

  seedTable(path: string, result: Table | BackendError): void {
    this.tables.set(path, structuredClone(result));
  }

  writtenTable(path: string): Table | undefined {
    const stored = this.tables.get(path);
    return stored && !isError(stored) ? structuredClone(stored) : undefined;
  }

  writtenText(path: string): string | undefined {
    return this.texts.get(path);
  }

  seedTemplate(name: string, result: TemplateType[] | BackendError): void {
    this.templates.set(name, structuredClone(result));
  }

  /** Every audio export that started, oldest first. */
  exports(): AudioExportRequest[] {
    return structuredClone(this.exportLog);
  }

  /** The next audio export stops after its first progress report until the returned call. */
  holdExports(): () => void {
    let release: () => void = () => {};
    this.exportGate = new Promise<void>((resolve) => {
      release = resolve;
    });
    return () => {
      this.exportGate = null;
      release();
    };
  }

  /** Holds exports after they report 1, as the engine does while the file goes to disk. */
  holdExportsAtEnd(): () => void {
    let release: () => void = () => {};
    this.exportEndGate = new Promise<void>((resolve) => {
      release = resolve;
    });
    return () => {
      this.exportEndGate = null;
      release();
    };
  }

  /** A file already there, for an export that may not replace it. */
  seedAudioFile(path: string): void {
    this.audioFiles.add(path);
  }

  hasAudioFile(path: string): boolean {
    return this.audioFiles.has(path);
  }

  failNextExport(error: BackendError): void {
    this.exportFailure = error;
  }

  /** What `analyzeMedia` finds at the start of `path` when no channel is left out. */
  seedLtcHint(path: string, hint: LtcHint): void {
    this.ltcHints.set(path, hint);
  }

  /** What `scanLtc` returns for `path`; with none given the file has no LTC. */
  seedLtcReport(path: string, report: LtcReport): void {
    this.ltcReports.set(path, structuredClone(report));
  }

  /** The mono samples `readWindow` cuts from; a file with none seeded cannot be read. */
  seedSamples(path: string, samples: Float32Array): void {
    this.samples.set(path, samples);
  }

  /** Every `readWindow` call: the path, the channels left out, the first frame and the count. */
  windows(): [string, number[], number, number][] {
    return structuredClone(this.windowLog);
  }

  /** Every `analyzeMedia` call: the path and the channels left out, in order. */
  analyses(): [string, number[]][] {
    return structuredClone(this.analysisLog);
  }

  /** The paths of the analyses the page cancelled, in order. */
  cancelledAnalyses(): string[] {
    return [...this.cancelLog];
  }

  /** Analyses wait until the returned call, so the page can drop one under way. */
  holdAnalyses(): () => void {
    let release: () => void = () => {};
    this.analysisGate = new Promise<void>((resolve) => {
      release = resolve;
    });
    return () => {
      this.analysisGate = null;
      release();
    };
  }

  seedMedia(path: string, result: MediaAnalysis | BackendError): void {
    this.media.set(path, result);
  }

  markMediaMissing(path: string): void {
    this.missingMedia.add(path);
  }

  queuePick(value: string | string[] | null): void {
    this.picks.push(value);
  }

  dropFiles(paths: string[]): void {
    for (const handler of [...this.dropHandlers]) handler(paths);
  }

  requestOpen(paths: string[], unreadable: string[] = []): void {
    for (const handler of [...this.openHandlers]) handler({ paths, unreadable });
  }

  async requestClose(): Promise<boolean> {
    for (const handler of [...this.closeHandlers]) {
      if (!(await handler())) return false;
    }
    return true;
  }

  async openProject(path: string): Promise<OpenedProject> {
    const stored = this.projects.get(path);
    if (!stored) throw { code: "io", message: `No such file: ${path}` } satisfies BackendError;
    if ("code" in stored) throw stored;
    const project = structuredClone(stored);
    this.videos.clear();
    // A file from before the field has none.
    for (const track of project.tracks) {
      track.ltcChannels ??= [];
      for (const slot of SLOTS) {
        const ref = track.media[slot];
        if (!ref) continue;
        ref.offsetSeconds ??= 0;
        ref.hidden ??= false;
        ref.gainDb ??= 0;
        // Before version 8 an aux slot played no sound.
        ref.muted ??= slot !== "main";
      }
    }
    for (const type of project.cueTypes) type.osc ??= "";
    Object.assign(project, tidyVisibility(withVisibilityFields(project)));
    for (const cue of project.cues) {
      cue.osc ??= "";
      cue.command ??= "";
    }
    const media: MediaStatus[] = [];
    for (const track of project.tracks) {
      for (const slot of SLOTS) {
        const ref = track.media[slot];
        if (!ref) continue;
        const resolvedPath = this.missingMedia.has(ref.absolutePath) ? null : ref.absolutePath;
        media.push({ trackId: track.id, slot, resolvedPath });
      }
    }
    return {
      path,
      project,
      media,
      backupOf: this.origins.get(path) ?? null,
      stamp: this.stamps.get(path) ?? null,
    };
  }

  async backupFolder(): Promise<string> {
    return this.settings.backup.folder ?? DEFAULT_BACKUP_FOLDER;
  }

  async backupProject(
    name: string,
    stamp: string,
    project: ProjectDocument,
    path: string | null,
  ): Promise<string> {
    const invalid = nameError(name);
    if (invalid) throw invalid;
    if (!STAMP.test(stamp))
      throw { code: "invalidName", message: "bad stamp" } satisfies BackendError;
    const folder = await this.backupFolder();
    const written = joinPath(folder, `${name} ${stamp}.cuebo`);
    this.backupList.push({
      path: written,
      name,
      key: path,
      stamp,
      project: structuredClone(project),
    });
    return written;
  }

  async saveProject(
    path: string,
    project: ProjectDocument,
    mode: "replace" | "create" = "replace",
    expectedStamp?: string,
  ): Promise<string | null> {
    const failure = this.saveFailure;
    this.saveFailure = null;
    if (failure) throw failure;
    if (mode === "create" && this.projects.has(path)) {
      throw { code: "exists", message: `Already there: ${path}` } satisfies BackendError;
    }
    const stamp = this.stamps.get(path);
    if (expectedStamp !== undefined && stamp !== undefined && stamp !== expectedStamp) {
      throw { code: "changed", message: `Changed since: ${path}` } satisfies BackendError;
    }
    this.seedProject(path, project);
    return this.stamps.get(path) ?? null;
  }

  async readTable(path: string): Promise<Table> {
    const stored = this.tables.get(path);
    if (!stored)
      throw { code: "notFound", message: `No such file: ${path}` } satisfies BackendError;
    if (isError(stored)) throw stored;
    return structuredClone(stored);
  }

  async readText(path: string): Promise<string> {
    const text = this.texts.get(path);
    if (text === undefined) {
      throw { code: "notFound", message: `No such file: ${path}` } satisfies BackendError;
    }
    return text;
  }

  async writeTable(
    path: string,
    table: Table,
    mode: "replace" | "create",
    options?: TableWriteOptions,
  ): Promise<void> {
    if (table.delimiter === "semicolon") throw SEMICOLON_REFUSED;
    if (mode === "create" && this.tables.has(path)) {
      throw { code: "exists", message: `Already there: ${path}` } satisfies BackendError;
    }
    this.tables.set(path, structuredClone(table));
    this.boms.set(path, options?.bom ?? table.delimiter === "comma");
  }

  async writeText(path: string, text: string, mode: "replace" | "create"): Promise<void> {
    if (mode === "create" && this.texts.has(path)) {
      throw { code: "exists", message: `Already there: ${path}` } satisfies BackendError;
    }
    this.texts.set(path, text);
  }

  /** Whether the last table written to `path` got a byte-order mark. */
  writtenBom(path: string): boolean | undefined {
    return this.boms.get(path);
  }

  async listTemplates(): Promise<string[]> {
    // As the desktop shell sorts: by the lower-case name, then as written.
    const key = (name: string) => [name.toLowerCase(), name] as const;
    const before = (a: string, b: string) => (a < b ? -1 : a > b ? 1 : 0);
    return [...this.templates.keys()].sort((a, b) => {
      const [la, ra] = key(a);
      const [lb, rb] = key(b);
      return before(la, lb) || before(ra, rb);
    });
  }

  async loadTemplate(name: string): Promise<TemplateType[]> {
    const invalid = nameError(name);
    if (invalid) throw invalid;
    const stored = this.templates.get(name);
    if (!stored) throw { code: "io", message: `No such template: ${name}` } satisfies BackendError;
    if (isError(stored)) throw stored;
    return structuredClone(stored);
  }

  async saveTemplate(
    name: string,
    types: TemplateType[],
    mode: "replace" | "create",
  ): Promise<void> {
    const invalid = nameError(name);
    if (invalid) throw invalid;
    if (mode === "create" && this.templates.has(name)) {
      throw { code: "exists", message: `Already there: ${name}` } satisfies BackendError;
    }
    this.templates.set(
      name,
      types.map(({ name, color, osc }) => ({ name, color, osc: osc ?? "" })),
    );
  }

  async analyzeMedia(
    path: string,
    excludeChannels: number[] = [],
    signal?: AbortSignal,
  ): Promise<MediaAnalysis> {
    this.analysisLog.push([path, [...excludeChannels]]);
    signal?.addEventListener("abort", () => this.cancelLog.push(path), { once: true });
    if (this.analysisGate) await this.analysisGate;
    if (signal?.aborted) throw { code: "cancelled", message: "cancelled" } satisfies BackendError;
    const seeded = this.media.get(path);
    if (isError(seeded)) throw seeded;
    // A video is taken to have no sound unless the test seeds one.
    if (!seeded && isVideoFile(path)) {
      throw { code: "noAudio", message: `${path} has no audio` } satisfies BackendError;
    }
    const analysis = seeded ?? syntheticAnalysis(path);
    // As the engine: with channels left out it does not look for LTC.
    const ltcHint = excludeChannels.length === 0 ? (this.ltcHints.get(path) ?? null) : null;
    return { ...analysis, ltcHint };
  }

  async readWindow(
    path: string,
    excludeChannels: number[],
    startFrame: number,
    frames: number,
    signal?: AbortSignal,
  ): Promise<Float32Array> {
    this.windowLog.push([path, [...excludeChannels], startFrame, frames]);
    if (signal?.aborted) throw { code: "cancelled", message: "cancelled" } satisfies BackendError;
    if (frames > MAX_WINDOW_FRAMES) {
      throw { code: "invalid", message: "too long" } satisfies BackendError;
    }
    const samples = this.samples.get(path);
    if (!samples) throw { code: "unsupportedMedia", message: "no samples" } satisfies BackendError;
    return samples.slice(startFrame, startFrame + frames);
  }

  async scanLtc(path: string, signal?: AbortSignal): Promise<LtcReport> {
    if (signal?.aborted) throw { code: "cancelled", message: "cancelled" } satisfies BackendError;
    const seeded = this.ltcReports.get(path);
    if (seeded) return structuredClone(seeded);
    const seededMedia = this.media.get(path);
    const media = seededMedia && !isError(seededMedia) ? seededMedia : syntheticAnalysis(path);
    return { sampleRate: media.sampleRate, channels: media.channels, complete: false, found: [] };
  }

  async loadSettings(): Promise<Settings> {
    return structuredClone(this.settings);
  }

  async saveSettings(settings: Settings): Promise<void> {
    this.settings = structuredClone(settings);
  }

  async pickProjectToOpen(): Promise<string | null> {
    return this.nextPick();
  }

  async pickProjectSavePath(_suggestedName: string): Promise<string | null> {
    return this.nextPick();
  }

  async pickMediaFiles(): Promise<string[]> {
    const pick = this.picks.shift();
    if (Array.isArray(pick)) return pick;
    return pick ? [pick] : [];
  }

  async pickSlotFile(): Promise<string | null> {
    return this.nextPick();
  }

  async pickTableToImport(): Promise<string | null> {
    return this.nextPick();
  }

  async pickTableSavePath(
    _suggestedName: string,
    _format: "csv" | "tab" | "html",
  ): Promise<string | null> {
    return this.nextPick();
  }

  async pickFolder(_defaultPath?: string): Promise<string | null> {
    return this.nextPick();
  }

  async pickAudioSavePath(_suggestedName: string): Promise<string | null> {
    return this.nextPick();
  }

  async exportAudio(
    request: AudioExportRequest,
    onProgress: (fraction: number) => void,
  ): Promise<AudioExportDone> {
    if (this.exporting)
      throw { code: "busy", message: "an export is running" } satisfies BackendError;
    this.exporting = true;
    this.exportCancelled = false;
    try {
      const failure = this.exportFailure;
      this.exportFailure = null;
      if (failure) throw failure;
      if (!request.overwrite && this.audioFiles.has(request.outPath)) {
        throw { code: "exists", message: "a file is already there" } satisfies BackendError;
      }
      const samples = request.track.preRollSamples + request.track.frames;
      if (!fitsInWav(samples, request.layout === "ltcOnly" ? 1 : 2)) {
        throw {
          code: "tooLarge",
          message: "past the 4 GB a WAV file can hold",
        } satisfies BackendError;
      }
      this.exportLog.push(structuredClone(request));
      for (const fraction of [0, 0.25, 0.5, 0.75]) {
        onProgress(fraction);
        await (this.exportGate ?? Promise.resolve());
        if (this.exportCancelled) {
          throw { code: "cancelled", message: "cancelled" } satisfies BackendError;
        }
      }
      onProgress(1);
      // Past this point a cancel comes too late.
      await (this.exportEndGate ?? Promise.resolve());
      this.audioFiles.add(request.outPath);
      return { outPath: request.outPath, sampleRate: request.track.sampleRate, samples };
    } finally {
      this.exporting = false;
    }
  }

  async cancelAudioExport(): Promise<void> {
    this.exportCancelled = true;
  }

  /** What `eosSend` was given, in order. */
  readonly eosSent: { host: string; port: number; messages: EosMessage[] }[] = [];

  async eosSend(host: string, port: number, messages: EosMessage[]): Promise<EosReport> {
    this.eosSent.push({ host, port, messages });
    return { sent: messages.length, errors: [], complete: true };
  }

  onFilesDropped(handler: (paths: string[]) => void): () => void {
    this.dropHandlers.add(handler);
    return () => this.dropHandlers.delete(handler);
  }

  onProjectsToOpen(handler: (asked: ProjectsToOpen) => void): () => void {
    this.openHandlers.add(handler);
    return () => this.openHandlers.delete(handler);
  }

  private menuHandlers = new Set<(id: string) => void>();
  onMenuItem(handler: (id: string) => void): () => void {
    this.menuHandlers.add(handler);
    return () => this.menuHandlers.delete(handler);
  }
  /** Every list of keys the page gave the macOS menu, the last one last. */
  readonly menuKeys: MenuKey[][] = [];
  async setMenuAccelerators(items: readonly MenuKey[]): Promise<void> {
    this.menuKeys.push([...items]);
  }
  /** Every list of ticks the page gave the macOS menu, the last one last. */
  readonly menuChecks: MenuCheck[][] = [];
  async setMenuChecked(items: readonly MenuCheck[]): Promise<void> {
    this.menuChecks.push([...items]);
  }
  /** An item of the macOS menu is chosen, as the shell would tell it. */
  chooseMenuItem(id: string): void {
    for (const handler of [...this.menuHandlers]) handler(id);
  }

  /** How many times the log folder was asked for. */
  logFolderOpens = 0;
  async openLogFolder(): Promise<void> {
    this.logFolderOpens += 1;
  }

  /** What the page would have written to the log. */
  pageErrors: { message: string; stack?: string }[] = [];
  async logPageError(message: string, stack?: string): Promise<void> {
    this.pageErrors.push({ message, stack });
  }

  onCloseRequested(handler: () => Promise<boolean>): () => void {
    this.closeHandlers.add(handler);
    return () => this.closeHandlers.delete(handler);
  }

  setWindowTitle(title: string): void {
    this.title = title;
    if (typeof document !== "undefined") document.title = title;
  }

  fileName(path: string): string {
    return fileNameOf(path);
  }

  async serveVideo(trackId: string, slot: VideoSlot, path: string): Promise<string> {
    if ((slot !== "aux1" && slot !== "aux2") || !isVideoFile(path) || this.missingMedia.has(path)) {
      throw { code: "invalid", message: `${path} is not a video file` } satisfies BackendError;
    }
    this.videos.set(`${trackId}\n${slot}`, path);
    this.videoVersion += 1;
    return `memory-media://localhost/${encodeURIComponent(trackId)}/${slot}?v=${this.videoVersion}`;
  }

  async unserveVideo(trackId: string, slot: VideoSlot): Promise<void> {
    this.videos.delete(`${trackId}\n${slot}`);
  }

  async clearVideos(): Promise<void> {
    this.videos.clear();
  }

  /** The file a slot serves, for tests. */
  servedVideo(trackId: string, slot: VideoSlot): string | null {
    return this.videos.get(`${trackId}\n${slot}`) ?? null;
  }

  private nextPick(): string | null {
    const pick = this.picks.shift();
    if (Array.isArray(pick)) return pick[0] ?? null;
    return pick ?? null;
  }
}

const OFF_SLOT: LtcSlotStatus = { state: "off", device: null, lastChannels: null };

/** The status of an engine that has a device and no timecode in. */
export const MEMORY_STATUS: EngineStatus = {
  device: { name: "Speakers", channels: 2, sampleRate: 48000 },
  problem: null,
  mediaProblem: null,
  cacheProblem: null,
  mtc: { state: "off", message: null },
  artnet: { state: "off", message: null },
  virtualMidi: true,
  timecodeIn: {
    state: "off",
    rate: null,
    timecode: null,
    problem: null,
    otherTrackId: null,
    device: null,
  },
  underruns: 0,
  preparing: null,
};

/**
 * A playback engine the test moves by hand: it answers with the lists and the status it was
 * given, tells what the interface sent it, and says what the test makes it say.
 */
const KNOWN_FRAME_RATES = new Set(["24", "25", "29.97", "30"]);
const RECENT_TRACKS = 8;

export class MemoryAudio implements AudioPort {
  outputs: AudioDevice[] = [];
  inputs: AudioInputDevice[] = [];
  ports: string[] = [];
  inputPorts: string[] = [];
  interfaces: NetworkInterface[] = [];
  /** Every command the interface sent, in order, as `[name, ...arguments]`. */
  sent: [string, ...unknown[]][] = [];
  /** The messages last set for each track, and how many times they were set. */
  oscEvents = new Map<string, OscEvent[]>();
  oscSets = 0;
  loopStates: OscLoopState[] = [];
  statuses: OscStatusState[] = [];
  private commandHandlers = new Set<(command: OscCommand) => void>();
  private current: EngineStatus = structuredClone(MEMORY_STATUS);
  private statusHandlers = new Set<(status: EngineStatus) => void>();
  private transportHandlers = new Set<(state: EngineTransportState) => void>();
  /** The loop the engine holds, as the interface sent it; none is kept while chasing. */
  loop: LoopRange | null = null;
  private chasing = false;
  private heard: { trackId: string | null; positionSamples: number } | null = null;
  private seeked = false;

  /** How many times the interface asked to stop chasing. */
  stopChasingCount(): number {
    return this.sent.filter(([name]) => name === "stopChasing").length;
  }

  /** The engine's status changes by `patch`, and the interface hears of it. */
  setStatus(patch: Partial<EngineStatus>): void {
    this.current = { ...this.current, ...patch };
    for (const handler of [...this.statusHandlers]) handler(this.current);
  }

  /** What the engine says about slot 2 or 3 (`index` 0 or 1); the other slot stays as it was. */
  setLtcSlotState(index: number, patch: Partial<LtcSlotStatus>): void {
    const slots: LtcSlotStatus[] = Array.from({ length: LTC_SLOT_COUNT }, (_, at) => ({
      ...OFF_SLOT,
      ...this.current.ltcSlots?.[at],
    }));
    const before = slots[index] ?? OFF_SLOT;
    slots[index] = {
      state: patch.state ?? before.state,
      device: patch.device === undefined ? before.device : patch.device,
      lastChannels: patch.lastChannels === undefined ? before.lastChannels : patch.lastChannels,
    };
    this.setStatus({ ltcSlots: slots });
  }

  /** What the engine says about slot 1's device; running until told otherwise. */
  setMusicSlot(patch: Partial<MusicSlotStatus>): void {
    const before = this.current.musicSlot ?? { state: "running", wanted: null, lastChannels: null };
    this.setStatus({ musicSlot: { ...before, ...patch } });
  }

  /** What the engine says about the incoming timecode. */
  setTimecodeIn(patch: Partial<TimecodeInStatus>): void {
    const before = this.current.timecodeIn ?? MEMORY_STATUS.timecodeIn;
    if (before) this.setStatus({ timecodeIn: { ...before, ...patch } });
  }

  /** The engine says where the playhead is; the seq defaults to the last one it was sent. */
  emitTransport(state: Partial<EngineTransportState>): void {
    const lastSeq = this.sent.reduce(
      (seq, [, first]) => (typeof first === "number" ? first : seq),
      0,
    );
    const full: EngineTransportState = {
      seq: lastSeq,
      status: "stopped",
      trackId: null,
      positionSamples: 0,
      sampleRate: 48000,
      driver: "app",
      loop: null,
      heardAtMs: null,
      ...state,
    };
    if (!("loop" in state)) this.playLoop(full);
    if (!("heardAtMs" in state)) full.heardAtMs = full.status === "playing" ? Date.now() : null;
    this.playing = full.status === "playing";
    this.heard = { trackId: full.trackId, positionSamples: full.positionSamples };
    this.seeked = false;
    for (const handler of [...this.transportHandlers]) handler(full);
  }

  // As the engine does: crossing B while playing goes back to A; a seek past B plays on.
  private playLoop(state: EngineTransportState): void {
    // Timecode coming in ends the loop, and it stays ended after the chase.
    this.chasing = state.driver === "chase";
    if (this.chasing) this.loop = null;
    const span = state.trackId === null ? null : this.span(state.trackId);
    if (!span) return;
    const { a, b, rate } = span;
    state.loop = { startSeconds: a / rate, endSeconds: b / rate };
    const before = this.heard?.trackId === state.trackId ? this.heard.positionSamples : null;
    const crossed = !this.seeked && before !== null && before < b && state.positionSamples >= b;
    if (state.status === "playing" && crossed) {
      state.positionSamples = a + ((state.positionSamples - b) % (b - a));
    }
  }

  // The span the core plays, in samples of the track: ordered, inside it, at least a frame.
  private span(trackId: string): { a: number; b: number; rate: number } | null {
    const loop = this.loop;
    const track = this.known().get(trackId);
    if (!loop || loop.trackId !== trackId || !track) return null;
    const rate = track.sampleRate;
    const [x, y] = [Math.round(loop.startSeconds * rate), Math.round(loop.endSeconds * rate)];
    const a = Math.max(Math.min(x, y), 0);
    const b = Math.min(Math.max(x, y), track.frames);
    const [num, den] = exactFps(track.frameRate);
    return b > a && (b - a) * num >= rate * den ? { a, b, rate } : null;
  }

  /** An OSC command comes in, as the shell would tell it. */
  emitOscCommand(command: OscCommand): void {
    for (const handler of [...this.commandHandlers]) handler(command);
  }

  async setOscEvents(trackId: string, events: OscEvent[]): Promise<{ refused: number }> {
    this.oscSets += 1;
    this.oscEvents.set(trackId, structuredClone(events));
    return { refused: events.filter((event) => !("ok" in parseCell(event.text))).length };
  }
  onOscCommand(handler: (command: OscCommand) => void): () => void {
    this.commandHandlers.add(handler);
    return () => this.commandHandlers.delete(handler);
  }

  async devices(): Promise<AudioDevice[]> {
    return this.outputs;
  }
  async midiPorts(): Promise<string[]> {
    return this.ports;
  }
  async inputDevices(): Promise<AudioInputDevice[]> {
    return this.inputs;
  }
  async midiInputPorts(): Promise<string[]> {
    return this.inputPorts;
  }
  async networkInterfaces(): Promise<NetworkInterface[]> {
    return this.interfaces;
  }
  async status(): Promise<EngineStatus> {
    return this.current;
  }
  onStatus(handler: (status: EngineStatus) => void): () => void {
    this.statusHandlers.add(handler);
    return () => this.statusHandlers.delete(handler);
  }
  onTransport(handler: (state: EngineTransportState) => void): () => void {
    this.transportHandlers.add(handler);
    return () => this.transportHandlers.delete(handler);
  }
  load(
    seq: number,
    track: EngineTrack | null,
    next?: { next: EngineTrack | null; endAction: EndOfTrack },
  ): void {
    this.sent.push(next ? ["load", seq, track, next] : ["load", seq, track]);
    this.playing = false;
  }
  edit(
    seq: number,
    track: EngineTrack,
    next?: { next: EngineTrack | null; endAction: EndOfTrack },
    resume?: { positionSamples: number; play: boolean },
  ): void {
    this.sent.push(["edit", seq, track, next, resume]);
    // Without a next track it is only retimed.
    if (next) this.playing = resume?.play ?? false;
  }
  play(seq: number): void {
    this.sent.push(["play", seq]);
    this.playing = true;
  }
  pause(seq: number): void {
    this.sent.push(["pause", seq]);
    this.playing = false;
  }
  seek(seq: number, positionSamples: number): void {
    this.sent.push(["seek", seq, positionSamples]);
    this.seeked = true;
  }
  setReturnToStart(seq: number, enabled: boolean): void {
    this.sent.push(["returnToStart", seq, enabled]);
  }
  setLevels(levels: EngineLevels): void {
    this.sent.push(["levels", levels]);
  }
  setNext(next: EngineTrack | null, endAction: EndOfTrack): void {
    this.sent.push(["next", next, endAction]);
  }
  stopChasing(): void {
    this.sent.push(["stopChasing"]);
  }
  setTracks(tracks: EngineTrack[]): void {
    this.sent.push(["tracks", tracks]);
  }
  async setSlotMix(trackId: string, mix: [SlotMix, SlotMix, SlotMix]): Promise<void> {
    this.sent.push(["slotMix", structuredClone(mix), trackId]);
  }

  /** Every `watchMeters` call, in order. */
  meterWatches: boolean[] = [];
  private meterHandlers = new Set<(slots: SlotLevels[]) => void>();
  private meterTimer: ReturnType<typeof setInterval> | null = null;
  private meterLevels: SlotLevels[] | null = null;
  private playing = false;

  /** One report now, as the shell would send it, watched or not. */
  emitMeters(slots: SlotLevels[]): void {
    for (const handler of [...this.meterHandlers]) handler(structuredClone(slots));
  }

  /** What the meters say from now on; null goes back to the made-up levels. */
  setMeterLevels(slots: SlotLevels[] | null): void {
    this.meterLevels = slots ? structuredClone(slots) : null;
  }

  // Music near −6 dBFS on the first two channels and LTC near −12 dBFS on the rest, while playing.
  private madeUpLevels(): SlotLevels[] {
    const music = this.playing ? 0.5 : 0;
    const ltc = this.playing ? 0.25 : 0;
    const channels = this.current.device?.channels ?? 2;
    const slots: SlotLevels[] = [
      {
        slot: 1,
        live: false,
        peaks: Array.from({ length: channels }, (_, at) => (at < 2 ? music : ltc)),
      },
    ];
    this.current.ltcSlots?.forEach((info, index) => {
      if (info.state === "off") return;
      const count = info.device?.channels ?? info.lastChannels ?? 2;
      slots.push({ slot: (index + 2) as 2 | 3, live: false, peaks: Array(count).fill(ltc) });
    });
    return slots;
  }

  async watchMeters(on: boolean): Promise<void> {
    this.meterWatches.push(on);
    if (!on) {
      if (this.meterTimer) clearInterval(this.meterTimer);
      this.meterTimer = null;
      return;
    }
    this.meterTimer ??= setInterval(() => {
      const slots = this.meterLevels ? structuredClone(this.meterLevels) : this.madeUpLevels();
      for (const handler of [...this.meterHandlers]) handler(slots);
    }, 1000 / 30);
  }
  onMeters(listener: (slots: SlotLevels[]) => void): () => void {
    this.meterHandlers.add(listener);
    return () => this.meterHandlers.delete(listener);
  }

  cacheBytes = 0;
  cacheKept = 0;
  cacheFailure: string | null = null;

  async clearCache(): Promise<CacheCleared> {
    this.sent.push(["clearCache"]);
    const removedBytes = this.cacheBytes;
    this.cacheBytes = 0;
    return { removedBytes, keptBytes: this.cacheKept, failed: this.cacheFailure };
  }

  async sendLoopState(state: OscLoopState): Promise<void> {
    this.loopStates.push(structuredClone(state));
  }

  async sendStatus(status: OscStatusState): Promise<void> {
    this.statuses.push(structuredClone(status));
  }

  async setLoop(range: LoopRange | null): Promise<void> {
    if (range) {
      const times = [range.startSeconds, range.endSeconds];
      if (!times.every((time) => Number.isFinite(time) && time >= 0)) {
        throw { code: "invalid", message: "a loop time is not a time" } satisfies BackendError;
      }
      const track = this.known().get(range.trackId);
      if (!track) {
        throw { code: "invalid", message: "the engine has no such track" } satisfies BackendError;
      }
      if (times.some((time) => Math.round(time * track.sampleRate) > track.frames)) {
        const message = "a loop time is past the end of the track";
        throw { code: "invalid", message } satisfies BackendError;
      }
    }
    this.sent.push(["loop", range]);
    if (!this.chasing) this.loop = range ? { ...range } : null;
  }

  // As the shell: the last show list, and the last few tracks loaded or promised next, newest
  // first; a frame rate the engine does not know is no track.
  private known(): Map<string, EngineTrack> {
    const known = new Map<string, EngineTrack>();
    const recent: EngineTrack[] = [];
    let show: EngineTrack[] = [];
    for (const [name, ...args] of this.sent) {
      const track = (
        name === "load" || name === "edit" ? args[1] : name === "next" ? args[0] : null
      ) as EngineTrack | null;
      const carried =
        name === "load" || name === "edit"
          ? (args[2] as { next: EngineTrack | null } | undefined)
          : null;
      if (track) recent.push(track);
      if (carried?.next) recent.push(carried.next);
      if (name === "tracks") show = args[0] as EngineTrack[];
    }
    const takes = (track: EngineTrack) => KNOWN_FRAME_RATES.has(track.frameRate);
    for (const track of show.filter(takes)) known.set(track.id, track);
    const seen = new Set<string>();
    const last = recent
      .reverse()
      .filter((track) => takes(track) && !seen.has(track.id) && seen.add(track.id))
      .slice(0, RECENT_TRACKS)
      .reverse();
    for (const track of last) known.set(track.id, track);
    return known;
  }
}
