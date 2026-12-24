export type FrameRate = "24" | "25" | "29.97" | "30";
export type Language = "en" | "vi";
export type MediaSlot = "main" | "aux1" | "aux2";
/** Media 2 and Media 3; `main` is always the music. */
export type VideoSlot = Exclude<MediaSlot, "main">;

export interface MediaRef {
  relativePath: string | null;
  absolutePath: string;
  /** Positive starts the video later than the music. Always 0 in `main`. */
  offsetSeconds: number;
  /** Always false in `main`. */
  hidden: boolean;
  /** From MIN_SLOT_GAIN_DB (silent) to 0. */
  gainDb: number;
  /** Always false in `main`. */
  muted: boolean;
}

export const MIN_SLOT_GAIN_DB = -60;

export interface Track {
  id: string;
  name: string;
  color: string;
  media: Record<MediaSlot, MediaRef | null>;
  frameRate: FrameRate;
  offsetFrames: number;
  preRollSeconds: number;
  /** null follows Settings > Tracks. */
  endOfTrack: EndOfTrack | null;
  /** Channels of the audio file that carry LTC, counted from 0; left out of the music. */
  ltcChannels: number[];
  /** Ids of the cue types this track hides, in the order of `cueTypes`; used in `perTrack`. */
  hiddenCueTypes: string[];
}

/** "advance" goes to the next track and waits at the start of its pre-roll. */
export type EndOfTrack = "stop" | "playNext" | "advance";

export interface CueType {
  id: string;
  name: string;
  color: string;
  hidden: boolean;
  locked: boolean;
  /** The OSC message that cues of this type send when their own is empty; "" is none. */
  osc: string;
}

/** One OSC message with one string argument, for ETC Eos. */
export interface EosMessage {
  address: string;
  text: string;
}

/** `errors`: the command-line replies from Eos that say "Error" or carry a code other than 0. */
export interface EosReport {
  sent: number;
  errors: string[];
  /** False when the wait for replies ran out, so some may not have been read. */
  complete: boolean;
}

export interface Cue {
  id: string;
  trackId: string;
  frame: number;
  typeId: string;
  label: string;
  number: string | null;
  fadeUp: number | null;
  fadeDown: number | null;
  fadeToNext: boolean;
  note: string;
  /** Null for a timecode cue. A follower's `frame` is still its resolved position. */
  trigger: Trigger | null;
  /** The text of an OSC message sent when the cue is reached; "" is none, and the type's is used. */
  osc: string;
  /** Free text for the receiving console; it is {Command} in an OSC message. */
  command: string;
}

export type TriggerKind = "withPrevious" | "afterPrevious";

export interface Trigger {
  kind: TriggerKind;
  delaySeconds: number;
}

/** `perTrack`: each track hides its own types. `project`: `CueType.hidden` hides for every track. */
export type CueTypeVisibility = "perTrack" | "project";

export interface ProjectDocument {
  tracks: Track[];
  cueTypes: CueType[];
  cues: Cue[];
  cueTypeVisibility: CueTypeVisibility;
}

export interface MediaStatus {
  trackId: string;
  slot: MediaSlot;
  resolvedPath: string | null;
}

export interface OpenedProject {
  path: string;
  project: ProjectDocument;
  media: MediaStatus[];
  /** The project's name when the file opened is one of its automatic backups. */
  backupOf: string | null;
  /** What the file was when read; a save given it refuses a file that changed since. */
  stamp: string | null;
}

/** LTC found in the first seconds of a file, as the waveform is read. */
export interface LtcHint {
  /** From 0. */
  channel: number;
  /** The timecode at sample 0 of the file, as a frame number of the day at `rate`; 0 without `rate`. */
  frame: number;
  /** null when the speed is not one Cuebo offers. */
  rate: FrameRate | null;
  measuredFps: number;
}

export interface MediaAnalysis {
  sampleRate: number;
  channels: number;
  frames: number;
  framesPerBucket: number;
  min: Float32Array;
  max: Float32Array;
  /** Looked for only when no channel is left out. */
  ltcHint: LtcHint | null;
  /** The version of the file that was read; null when the disk could not say. */
  stamp?: string | null;
}

/** A file the engine read, and the version of it, to compare with `MediaAnalysis.stamp`. */
export interface ReadFile {
  path: string;
  stamp: string;
}

export interface LtcRunInfo {
  startSample: number;
  /** `HH:MM:SS:FF`, or `HH:MM:SS;FF` for drop-frame. */
  timecode: string;
  frames: number;
}

export interface LtcOffsetSuggestion {
  /** The timecode at the first sample of the file, in frames at `rate`. */
  offsetFrames: number;
  /** The file's frame edge minus Cuebo's, in samples. */
  phaseSamples: number;
  consistent: boolean;
  /** Where the timecode jumps: the first sample of each run whose offset differs. */
  jumps: number[];
}

export interface LtcChannelReport {
  channel: number;
  rate: FrameRate | null;
  measuredFps: number;
  dropFrame: boolean;
  frames: number;
  truncated: boolean;
  runs: LtcRunInfo[];
  suggestion: LtcOffsetSuggestion | null;
}

export interface LtcReport {
  sampleRate: number;
  channels: number;
  /** false when the scan gave up before the end of the file. */
  complete: boolean;
  found: LtcChannelReport[];
}

export type NudgeUnit = "frames" | "seconds";
export interface NudgeStep {
  amount: number;
  unit: NudgeUnit;
}
export type CueColumn = "number" | "fade" | "note" | "trigger" | "osc" | "command";
/** "trigger" is two cells, TRIGGER and TRIGDELAY, each with its own width. */
export type SizedColumn = "time" | "type" | "trigDelay" | CueColumn;
export type TrackNumbering = "numberAndName" | "numberOnly" | "nameOnly";
export type RowHeight = "small" | "medium" | "large";

export type ChannelSource = "mute" | "left" | "right" | "mono" | "ltc";

export type InSource = "disabled" | "ltc" | "mtc" | "artnet";
/** Follow only shows the incoming timecode; Chase plays the music along with it. */
export type ChaseMode = "follow" | "chase";

export interface TimecodeInSettings {
  source: InSource;
  mode: ChaseMode;
  /** device null is the system's default input; channel counts from 0. */
  ltc: { device: string | null; channel: number };
  /** port null is the virtual input named Cuebo In. */
  mtc: { port: string | null };
  /** stream null takes every stream. */
  artnet: { interface: string | null; stream: number | null };
  offsetFrames: number;
  freewheelFrames: number;
}

export const MAX_FREEWHEEL_FRAMES = 250;

export const MAX_OSC_DESTINATIONS = 5;

export const LTC_SLOT_COUNT = 2;
export const MAX_LTC_DELAY_MS = 250;

/** Slot 2 or 3: its LTC, and the music when `music` is on; its channels are in `routes` by name. */
export interface LtcSlotSetting {
  enabled: boolean;
  /** null: none chosen yet. */
  device: string | null;
  /** The backend's id of the device chosen; absent for one saved by label. */
  deviceId?: string;
  /** Shifts what the slot plays to make up for a latency the system reports wrongly. */
  delayMs: number;
  music: boolean;
}

export const DEFAULT_LTC_SLOT: LtcSlotSetting = {
  enabled: false,
  device: null,
  delayMs: 0,
  music: false,
};

/** The cap of the long tracks' cache on disk, in GB of 1024³ bytes. */
export const CACHE_CAP_GB = { min: 1, max: 1024, default: 20 } as const;

export function normalizeCacheCapGb(raw: unknown): number {
  const fits = typeof raw === "number" && raw >= CACHE_CAP_GB.min && raw <= CACHE_CAP_GB.max;
  return fits ? raw : CACHE_CAP_GB.default;
}

/** By id when both have one: a label can pass to another device as devices come and go. */
export function namesDevice(
  chosen: { device: string | null; deviceId?: string },
  device: { name: string; id?: string },
): boolean {
  return chosen.deviceId !== undefined && device.id !== undefined
    ? chosen.deviceId === device.id
    : chosen.device === device.name;
}

/** Two slots whatever was read: a missing or damaged one goes back to its own default. */
export function normalizeLtcSlots(raw: unknown): LtcSlotSetting[] {
  const list = Array.isArray(raw) ? raw : [];
  const slots = readLtcSlots(list);
  // Two slots on one device would open it twice; the later one waits, off, as the shell reads it.
  return slots.map((slot, index) =>
    slot.enabled &&
    slot.device !== null &&
    slots
      .slice(0, index)
      .some(
        (one) => one.enabled && namesDevice(one, { name: slot.device ?? "", id: slot.deviceId }),
      )
      ? { ...slot, enabled: false }
      : slot,
  );
}

function readLtcSlots(list: readonly unknown[]): LtcSlotSetting[] {
  return Array.from({ length: LTC_SLOT_COUNT }, (_, index) => {
    const slot: unknown = list[index];
    const found =
      typeof slot === "object" && slot !== null ? (slot as Record<string, unknown>) : {};
    const { enabled, device, deviceId, delayMs, music } = found;
    const named = typeof device === "string" && device.trim() !== "" ? device : null;
    return {
      enabled: enabled === true,
      device: named,
      ...(named !== null && typeof deviceId === "string" && deviceId !== "" ? { deviceId } : {}),
      delayMs:
        typeof delayMs === "number" &&
        Number.isInteger(delayMs) &&
        Math.abs(delayMs) <= MAX_LTC_DELAY_MS
          ? delayMs
          : 0,
      music: music === true,
    };
  });
}

export interface OscDestination {
  name: string;
  host: string;
  port: number;
  /** A network interface by name; null lets the system choose. */
  interface: string | null;
  offsetMs: number;
}

export interface OscSettings {
  /** Off at first: a project from someone else must not send anything by itself. */
  send: boolean;
  muted: boolean;
  /** Off at first: sends `/cuebo/abloop/state` to every destination. */
  sendState: boolean;
  destinations: OscDestination[];
  listen: {
    enabled: boolean;
    /** null is 127.0.0.1, this computer only. */
    interface: string | null;
    port: number;
    /** IPv4 addresses; empty takes every sender that reaches the interface. */
    allowed: string[];
  };
}

export const MIN_OVERLAY_FONT_SIZE = 12;
export const MAX_OVERLAY_FONT_SIZE = 200;

export type OverlayAlign = "top" | "middle" | "bottom";
export type OverlayColor = "cueType" | "black" | "white";

export interface NotesOverlaySettings {
  enabled: boolean;
  fontSize: number;
  /** Shrinks the text until it fits the picture. */
  fit: boolean;
  align: OverlayAlign;
  color: OverlayColor;
  showCueId: boolean;
  /** `#RRGGBB` or `#RRGGBBAA`. */
  background: string;
}

export interface VideoSettings {
  notesOverlay: NotesOverlaySettings;
  windowOverlay: { timecode: boolean; countdown: boolean; logo: boolean };
  window: {
    /** A monitor by name; null is the main one. */
    monitor: string | null;
    x: number | null;
    y: number | null;
    width: number;
    height: number;
    fullscreen: boolean;
  };
}

export const DEFAULT_VIDEO_SETTINGS: VideoSettings = {
  notesOverlay: {
    enabled: false,
    fontSize: 48,
    fit: true,
    align: "bottom",
    color: "cueType",
    showCueId: true,
    background: "#000000B3",
  },
  windowOverlay: { timecode: true, countdown: true, logo: true },
  window: { monitor: null, x: null, y: null, width: 960, height: 540, fullscreen: false },
};

const OVERLAY_COLOUR = /^#(?:[0-9a-fA-F]{6}|[0-9a-fA-F]{8})$/;

function recordOf(value: unknown): Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : {};
}

const flag = (value: unknown, fallback: boolean) => (typeof value === "boolean" ? value : fallback);
const oneOf = <T extends string>(value: unknown, options: readonly T[], fallback: T): T =>
  options.includes(value as T) ? (value as T) : fallback;
const wholeOrNull = (value: unknown) =>
  typeof value === "number" && Number.isInteger(value) ? value : null;
const positive = (value: unknown, fallback: number) =>
  typeof value === "number" && Number.isInteger(value) && value > 0 ? value : fallback;

/** The video section whatever was read: each missing or damaged field gets its own default. */
export function normalizeVideoSettings(raw: unknown): VideoSettings {
  const found = recordOf(raw);
  const notes = recordOf(found.notesOverlay);
  const overlay = recordOf(found.windowOverlay);
  const window = recordOf(found.window);
  const fallback = DEFAULT_VIDEO_SETTINGS;
  const size = notes.fontSize;
  return {
    notesOverlay: {
      enabled: flag(notes.enabled, fallback.notesOverlay.enabled),
      fontSize:
        // Whole numbers only, as the shell reads them.
        typeof size === "number" && Number.isInteger(size)
          ? Math.min(MAX_OVERLAY_FONT_SIZE, Math.max(MIN_OVERLAY_FONT_SIZE, size))
          : fallback.notesOverlay.fontSize,
      fit: flag(notes.fit, fallback.notesOverlay.fit),
      align: oneOf(notes.align, ["top", "middle", "bottom"], fallback.notesOverlay.align),
      color: oneOf(notes.color, ["cueType", "black", "white"], fallback.notesOverlay.color),
      showCueId: flag(notes.showCueId, fallback.notesOverlay.showCueId),
      background:
        typeof notes.background === "string" && OVERLAY_COLOUR.test(notes.background)
          ? notes.background
          : fallback.notesOverlay.background,
    },
    windowOverlay: {
      timecode: flag(overlay.timecode, fallback.windowOverlay.timecode),
      countdown: flag(overlay.countdown, fallback.windowOverlay.countdown),
      logo: flag(overlay.logo, fallback.windowOverlay.logo),
    },
    window: {
      monitor:
        typeof window.monitor === "string" && window.monitor.trim() !== "" ? window.monitor : null,
      x: wholeOrNull(window.x),
      y: wholeOrNull(window.y),
      width: positive(window.width, fallback.window.width),
      height: positive(window.height, fallback.window.height),
      fullscreen: flag(window.fullscreen, fallback.window.fullscreen),
    },
  };
}

export interface Settings {
  language: Language | null;
  recentProjects: string[];
  trackDefaults: { frameRate: FrameRate; preRollSeconds: number };
  returnToStartOnStop: boolean;
  tracks: { numbering: TrackNumbering; skipToStartOnChange: boolean; endOfTrack: EndOfTrack };
  cues: {
    labelOnCreate: boolean;
    pauseWhileLabelling: boolean;
    defaultFadeSeconds: number | null;
    countdown: boolean;
    autoScroll: boolean;
    playheadFollowsDrag: boolean;
    rowHeight: RowHeight;
    columns: { id: CueColumn; shown: boolean }[];
    columnWidths: Partial<Record<SizedColumn, number>>;
  };
  layout: { breakdown: boolean; timelineShare: number; sideWidth: number };
  backup: { enabled: boolean; intervalMinutes: number; keep: number; folder: string | null };
  shortcuts: {
    nudge: { small: NudgeStep; medium: NudgeStep; large: NudgeStep };
    /** Absent means the stock key; null means no key. */
    bindings: Record<string, string | null>;
  };
  audioOutput: {
    /** null is the operating system's default output. */
    device: string | null;
    /** The backend's id of the device chosen; absent for one saved by label. */
    deviceId?: string;
    /** By device name; a device not listed gets the default routing. */
    routes: Record<string, ChannelSource[]>;
    volumeDb: number;
    /** Slots 2 and 3: LTC on devices of their own. Always two, in order. */
    ltcSlots: LtcSlotSetting[];
    /** GB of 1024³ bytes. */
    cacheCapGb: number;
  };
  timecode: {
    ltc: { levelDb: number; muted: boolean };
    /** port null is the virtual port named Cuebo. */
    mtc: { enabled: boolean; port: string | null; offsetFrames: number };
    /** interface is a name; null picks one. */
    artnet: {
      enabled: boolean;
      interface: string | null;
      mode: "broadcast" | "unicast";
      address: string;
      offsetFrames: number;
    };
  };
  timecodeIn: TimecodeInSettings;
  osc: OscSettings;
  video: VideoSettings;
  /** Where the export dialog last sent cues to ETC Eos. */
  exchange: { eos: { host: string; port: number } };
}

export const DEFAULT_SETTINGS: Settings = {
  language: null,
  recentProjects: [],
  trackDefaults: { frameRate: "30", preRollSeconds: 0 },
  returnToStartOnStop: false,
  tracks: { numbering: "numberAndName", skipToStartOnChange: true, endOfTrack: "stop" },
  cues: {
    labelOnCreate: false,
    pauseWhileLabelling: false,
    defaultFadeSeconds: null,
    countdown: true,
    autoScroll: true,
    playheadFollowsDrag: true,
    rowHeight: "medium",
    columns: [
      { id: "number", shown: true },
      { id: "fade", shown: true },
      { id: "note", shown: true },
      { id: "trigger", shown: false },
      { id: "osc", shown: false },
      { id: "command", shown: false },
    ],
    columnWidths: {},
  },
  layout: { breakdown: false, timelineShare: 0.6, sideWidth: 360 },
  backup: { enabled: true, intervalMinutes: 5, keep: 20, folder: null },
  shortcuts: {
    nudge: {
      small: { amount: 1, unit: "frames" },
      medium: { amount: 10, unit: "frames" },
      large: { amount: 5, unit: "seconds" },
    },
    bindings: {},
  },
  audioOutput: {
    device: null,
    routes: {},
    volumeDb: 0,
    ltcSlots: [{ ...DEFAULT_LTC_SLOT }, { ...DEFAULT_LTC_SLOT }],
    cacheCapGb: CACHE_CAP_GB.default,
  },
  timecode: {
    ltc: { levelDb: -18, muted: false },
    mtc: { enabled: false, port: null, offsetFrames: 0 },
    artnet: { enabled: false, interface: null, mode: "broadcast", address: "", offsetFrames: 0 },
  },
  timecodeIn: {
    source: "disabled",
    mode: "follow",
    ltc: { device: null, channel: 0 },
    mtc: { port: null },
    artnet: { interface: null, stream: null },
    offsetFrames: 0,
    freewheelFrames: 10,
  },
  osc: {
    send: false,
    muted: false,
    sendState: false,
    destinations: [],
    listen: { enabled: false, interface: null, port: 8000, allowed: [] },
  },
  video: structuredClone(DEFAULT_VIDEO_SETTINGS),
  exchange: { eos: { host: "", port: 3037 } },
};

/** `unreadable`: files whose path is not Unicode, named as best the shell can. */
export interface ProjectsToOpen {
  paths: string[];
  unreadable: string[];
}

export type BackendErrorCode =
  | "io"
  | "notAProject"
  | "newerVersion"
  | "invalid"
  | "unsupportedMedia"
  | "decode"
  | "noAudio"
  | "cancelled"
  | "exists"
  | "changed"
  | "invalidName"
  | "notATemplate"
  | "tooLarge"
  | "notText"
  | "busy"
  | "notFound"
  | "unreachable"
  | "notLive"
  | "noReply";

export interface TableWriteOptions {
  /** A UTF-8 byte-order mark at the start. Not given: yes for commas (for spreadsheets), no for tabs. */
  bom?: boolean;
}

export type Delimiter = "comma" | "semicolon" | "tab";

export interface Table {
  delimiter: Delimiter;
  rows: string[][];
  /** Set by the shell when the file was not UTF-8 or UTF-16 and was read as Latin-1. */
  legacyEncoding?: boolean;
}

export interface TemplateType {
  name: string;
  color: string;
  /** The type's OSC message; a version 1 template has none. */
  osc?: string;
}

export interface BackendError {
  code: BackendErrorCode;
  message: string;
}

export interface AudioDevice {
  /** The backend's id, absent where it would not last. */
  id?: string;
  name: string;
  channels: number;
  isDefault: boolean;
}

/** IPv4. */
export interface NetworkInterface {
  name: string;
  address: string;
  broadcast: string;
}

export interface OutputStatus {
  state: "off" | "running" | "failed";
  message: string | null;
}

/** An input device the engine can listen to for LTC. */
export interface AudioInputDevice {
  name: string;
  channels: number;
}

export type TimecodeInState = "off" | "noSignal" | "locking" | "locked" | "freewheel" | "stopped";
export type TimecodeInProblem = "inputDevice" | "portInUse" | "rateMismatch" | "otherTrack";

export interface TimecodeInStatus {
  state: TimecodeInState;
  /** The rate the sender uses, once known. */
  rate: FrameRate | null;
  /** `HH:MM:SS:FF`, or `HH:MM:SS;FF` for drop-frame; the sender's, before the track's offset. */
  timecode: string | null;
  problem: TimecodeInProblem | null;
  /** The track the incoming timecode belongs to, when `problem` is "otherTrack". */
  otherTrackId: string | null;
  /** The LTC input device open now, under its name in the list. Absent from older engines. */
  device?: string | null;
}

/** A device open now; `id` is the backend's, absent where it would not last. */
export interface OpenDevice {
  id?: string;
  name: string;
  channels: number;
  sampleRate: number;
}

export interface EngineStatus {
  /** null: the silent clock runs, there is no device. */
  device: OpenDevice | null;
  problem: {
    code: "noDevice" | "deviceOpen" | "deviceLost" | "media" | "cache";
    message: string;
    /** Only on a media problem the page words by itself; the message is then for the tooltip. */
    reason?: MediaReason;
    limitSeconds?: number;
  } | null;
  /** The track's problem, also while a device problem is `problem`. Absent from older engines. */
  mediaProblem?: EngineStatus["problem"];
  /** The cache's problem, also while another one is `problem`. Absent from older engines. */
  cacheProblem?: EngineStatus["problem"];
  mtc: OutputStatus;
  artnet: OutputStatus;
  /** false on Windows. */
  virtualMidi: boolean;
  timecodeIn: TimecodeInStatus;
  /** Absent from an engine that does not play LTC on devices of its own. */
  ltcSlots?: LtcSlotStatus[];
  /** Absent from an engine that does not send or listen for OSC. */
  osc?: OscStatus;
  /** Times the music ran dry since the device opened. Absent from an engine with no cache. */
  underruns?: number;
  /** The track whose cache is being made; it cannot play until it is done. */
  preparing?: { trackId: string; progress: number } | null;
  /** Media 2 and Media 3 of the loaded track. Absent from an engine without them. */
  aux?: [AuxState, AuxState];
  /**
   * What was read for the loaded track: its music, Media 2 and Media 3; null until the read
   * begins. Absent from an engine that does not say.
   */
  files?: [ReadFile | null, ReadFile | null, ReadFile | null];
  /** The music read ahead for the next track. */
  nextFile?: ReadFile | null;
  /** How much later every output plays so that the music on slots 2 and 3 keeps up. */
  outputDelayMs?: number;
  /** Absent from an engine that does not wait for slot 1's device: read as running. */
  musicSlot?: MusicSlotStatus;
}

export type MusicSlotState = "running" | "notConnected" | "connecting" | "failed" | "noDevice";

/** Slot 1: whether its device is open, or what Cuebo waits for. */
export interface MusicSlotStatus {
  state: MusicSlotState;
  /** The device Cuebo waits for; null is System default. */
  wanted: string | null;
  lastChannels: number | null;
  /** Running on another device than the one chosen. */
  standIn?: boolean;
}

/** What the engine makes of a Media 2/3 file. Preparing does not hold up Play: the slot is silent. */
export type AuxState =
  | { state: "empty" }
  | { state: "preparing"; progress: number }
  | { state: "ready" }
  | { state: "failed"; reason: AuxFailure };

export type AuxFailure =
  "noAudio" | "unreadable" | "damaged" | "diskFull" | "tooLong" | "notStarted";

export type MediaReason =
  "noAudio" | "diskFull" | "tooLong" | "noLength" | "cacheRead" | "cacheTooLarge" | "cacheWrite";

export type LtcSlotState = "off" | "running" | "lost" | "failed" | "sameAsMusic";

/** Slot 2 or 3, by place in `ltcSlots`. */
export interface LtcSlotStatus {
  state: LtcSlotState;
  device: OpenDevice | null;
  /** How many channels the device had when it was last open; null if it never was. */
  lastChannels: number | null;
  /** The device cannot keep up with slot 1's clock: its music is silent, its LTC plays on. */
  behind?: boolean;
  /** Its music was turned on while playing and waits for enough lead: silent for a moment. */
  joining?: boolean;
  /** Open on another device than the one it is set to. */
  standIn?: boolean;
}

export interface OscOutStatus {
  name: string;
  state: "off" | "sending" | "failed";
  sent: number;
  missed: number;
}

export interface OscInStatus {
  state: "off" | "listening" | "failed";
  problem: "portInUse" | "inputInterface" | "allowedSenders" | null;
  received: number;
  dropped: number;
  lastCommand: string | null;
}

export interface OscStatus {
  out: OscOutStatus[];
  in: OscInStatus;
}

/** A message the engine will send when the playhead reaches `sample`. */
export interface OscEvent {
  /** In samples of the track, from the first sample of its music. */
  sample: number;
  /** The destination, by place in the settings; a [name] in the text wins. */
  dest: number;
  text: string;
}

/** A command that came in over OSC, for the interface to run as it runs a key. */
export interface OscCommand {
  command: string;
  seconds?: number;
  cue?: string;
  track?: string | number;
  /** For `abloop`: on or off; absent toggles. */
  on?: boolean;
  /** For `abloopSet`, in seconds of the loaded track. */
  startSeconds?: number;
  endSeconds?: number;
  /**
   * On the 0–255 scale, already clamped by the shell: the level for `volumeSet`, the signed
   * step for `volumeAdjust`.
   */
  value?: number;
}

/** A stretch of one track that plays over and over, in seconds of that track. */
export interface LoopRange {
  trackId: string;
  startSeconds: number;
  endSeconds: number;
}

/** What `/cuebo/volume/state`, `/cuebo/transport/state` and `/cuebo/chase/state` say. */
export interface OscStatusState {
  /** Playing, whether the user or the incoming timecode started it. */
  playing: boolean;
  /** OUT on the 0–255 scale. */
  volume: number;
  chasing: boolean;
}

/** What `/cuebo/abloop/state` says of the loaded track's loop, in seconds of that track. */
export interface OscLoopState {
  on: boolean;
  startSeconds: number;
  endSeconds: number;
}

/** Who moves the playhead: the interface's commands, or the incoming timecode. */
export type TransportDriver = "app" | "chase";

/** Positions are in the track's samples, from the first sample of the music. */
export interface EngineTrack {
  id: string;
  mediaPath: string | null;
  sampleRate: number;
  frames: number;
  preRollSamples: number;
  frameRate: FrameRate;
  offsetFrames: number;
  ltcChannels: number[];
  mainGainDb: number;
  /** Media 2 and Media 3. */
  aux: [EngineAux | null, EngineAux | null];
}

/** How one slot sounds; changing it is `setSlotMix`, not a new load. */
export interface SlotMix {
  /** Positive starts the slot later than the music. */
  offsetSeconds: number;
  gainDb: number;
  muted: boolean;
}

export interface EngineAux extends SlotMix {
  path: string;
}

export interface EngineTransportState {
  /** The seq of the last transport command the engine applied. */
  seq: number;
  status: "stopped" | "playing" | "paused";
  trackId: string | null;
  positionSamples: number;
  sampleRate: number;
  driver: TransportDriver;
  /** The loop the engine is playing in the loaded track; null when it plays straight on. */
  loop: { startSeconds: number; endSeconds: number } | null;
  /** While playing, when `positionSamples` reaches the ear, in ms since the Unix epoch. */
  heardAtMs: number | null;
  /** A play waits for the track's music: the engine plays once it is prepared, unless paused. */
  playPending?: boolean;
}

export interface EngineLevels {
  volumeDb: number;
  ltcLevelDb: number;
  ltcMuted: boolean;
}

export type AudioExportLayout = "ltcOnly" | "ltcLeft" | "ltcRight";

export interface AudioExportRequest {
  /** Exactly what the interface sent the engine when it loaded this track. */
  track: EngineTrack;
  layout: AudioExportLayout;
  ltcLevelDbfs: number;
  outPath: string;
  /** false when Cuebo added the ending itself: the system dialog did not ask about that name. */
  overwrite: boolean;
}

export interface AudioExportDone {
  outPath: string;
  sampleRate: number;
  samples: number;
}

/** The playback engine. Transport commands and levels are sent without waiting. */
export interface AudioPort {
  devices(): Promise<AudioDevice[]>;
  midiPorts(): Promise<string[]>;
  inputDevices(): Promise<AudioInputDevice[]>;
  midiInputPorts(): Promise<string[]>;
  networkInterfaces(): Promise<NetworkInterface[]>;
  status(): Promise<EngineStatus>;
  onStatus(handler: (status: EngineStatus) => void): () => void;
  onTransport(handler: (state: EngineTransportState) => void): () => void;
  load(
    seq: number,
    track: EngineTrack | null,
    next?: { next: EngineTrack | null; endAction: EndOfTrack },
  ): void;
  /**
   * The loaded track, changed. With only a new offset or frame rate it plays on; else it loads
   * again, at `resume`. It changes nothing once the engine has moved on to the next track.
   */
  edit(
    seq: number,
    track: EngineTrack,
    next?: { next: EngineTrack | null; endAction: EndOfTrack },
    resume?: { positionSamples: number; play: boolean },
  ): void;
  play(seq: number): void;
  pause(seq: number): void;
  seek(seq: number, positionSamples: number): void;
  setReturnToStart(seq: number, enabled: boolean): void;
  setLevels(levels: EngineLevels): void;
  /** What to do when the loaded track ends; no seq, it changes nothing until then. */
  setNext(next: EngineTrack | null, endAction: EndOfTrack): void;
  /** Back to Follow: the engine stops moving the playhead by the incoming timecode. */
  stopChasing(): void;
  /**
   * What to send when the playhead of a track reaches each sample. `refused` counts the texts
   * the engine could not read, which it does not send.
   */
  setOscEvents(trackId: string, events: OscEvent[]): Promise<{ refused: number }>;
  onOscCommand(handler: (command: OscCommand) => void): () => void;
  /** Every track of the show, so the engine can name the one incoming timecode belongs to. */
  setTracks(tracks: EngineTrack[]): void;
  /** Refused with `invalid` for a track the engine was not given or a time that is not one. */
  setLoop(range: LoopRange | null): Promise<void>;
  /** Kept by the shell, which sends it only while Settings > OSC asks for it. */
  sendLoopState(state: OscLoopState): Promise<void>;
  /** The same; the shell sends only the messages whose value changed. */
  sendStatus(status: OscStatusState): Promise<void>;
  /** Levels come about 30 times a second while on; off, they stop. */
  watchMeters(on: boolean): Promise<void>;
  onMeters(listener: (slots: SlotLevels[]) => void): () => void;
  /** The cache of the current and the next track stays. */
  clearCache(): Promise<CacheCleared>;
  /**
   * The mix of track `trackId`: main, Media 2, Media 3. The main slot's offset and mute are
   * ignored, and so is a mix for a track the engine no longer has.
   */
  setSlotMix(trackId: string, mix: [SlotMix, SlotMix, SlotMix]): Promise<void>;
}

export interface CacheCleared {
  removedBytes: number;
  keptBytes: number;
  /** null when every file that should go went. */
  failed: string | null;
}

/** The peak of each output channel of a device slot since the last report, linear (1 is 0 dBFS). */
export interface SlotLevels {
  slot: 1 | 2 | 3;
  /** false when the slot runs on the silent clock or its device is not open yet. */
  live: boolean;
  peaks: number[];
}

export interface MenuKey {
  id: string;
  accelerator: string | null;
}

export interface MenuCheck {
  id: string;
  checked: boolean;
}

export interface Backend {
  /** null when there is no engine, as in the memory backend. */
  readonly audio: AudioPort | null;
  openProject(path: string): Promise<OpenedProject>;
  /** "create" (`exists`) and `expectedStamp` (`changed`) keep another's file from being lost. */
  saveProject(
    path: string,
    project: ProjectDocument,
    mode?: "replace" | "create",
    expectedStamp?: string,
  ): Promise<string | null>;
  /**
   * `excludeChannels` are left out of the waveform; with none, the start is searched for LTC.
   * Aborting `signal` stops the read, which then rejects with "cancelled".
   */
  analyzeMedia(
    path: string,
    excludeChannels?: number[],
    signal?: AbortSignal,
  ): Promise<MediaAnalysis>;
  /**
   * Reads the whole file for LTC; none found is an empty `found`, not an error. Aborting `signal`
   * stops the read, which then rejects with "cancelled".
   */
  scanLtc(path: string, signal?: AbortSignal): Promise<LtcReport>;
  /**
   * Mono samples of `path` from `startFrame`, mixed as `analyzeMedia` mixes the waveform; fewer
   * when the file ends first. At most MAX_WINDOW_FRAMES; aborting `signal` rejects with "cancelled".
   */
  readWindow(
    path: string,
    excludeChannels: number[],
    startFrame: number,
    frames: number,
    signal?: AbortSignal,
  ): Promise<Float32Array>;
  /**
   * Writes `<name> <stamp>.cuebo` in the backup folder. With the project's file `path`, 8 hex
   * digits made from it follow the name, so that each project has its own backups; resolves
   * to the path written.
   */
  backupProject(
    name: string,
    stamp: string,
    project: ProjectDocument,
    path: string | null,
  ): Promise<string>;
  /** The folder backups go to now: the chosen one, or the default one. */
  backupFolder(): Promise<string>;
  readTable(path: string): Promise<Table>;
  /** A whole text file, decoded as a table is, within the same size limit. */
  readText(path: string): Promise<string>;
  /** CSV is written with a byte order mark, TAB without; semicolons are refused. */
  writeTable(
    path: string,
    table: Table,
    mode: "replace" | "create",
    options?: TableWriteOptions,
  ): Promise<void>;
  /** Writes `text` as UTF-8, as it is; with "create" a file already there fails with `exists`. */
  writeText(path: string, text: string, mode: "replace" | "create"): Promise<void>;
  listTemplates(): Promise<string[]>;
  loadTemplate(name: string): Promise<TemplateType[]>;
  /** With "create", a template of that name is left alone and the call fails with `exists`. */
  saveTemplate(name: string, types: TemplateType[], mode: "replace" | "create"): Promise<void>;
  loadSettings(): Promise<Settings>;
  saveSettings(settings: Settings): Promise<void>;
  pickProjectToOpen(): Promise<string | null>;
  pickProjectSavePath(suggestedName: string): Promise<string | null>;
  pickMediaFiles(): Promise<string[]>;
  /** One file for Media 2 or 3, filtered by `SLOT_EXTENSIONS`. */
  pickSlotFile(): Promise<string | null>;
  pickTableToImport(): Promise<string | null>;
  pickTableSavePath(suggestedName: string, format: "csv" | "tab" | "html"): Promise<string | null>;
  pickFolder(defaultPath?: string): Promise<string | null>;
  pickAudioSavePath(suggestedName: string): Promise<string | null>;
  /**
   * Rejects with "cancelled" when `cancelAudioExport` stops it, "busy" when another export is
   * running, "tooLarge" past the 4 GB a WAV file holds, and the file error codes ("notFound",
   * "io", …) otherwise. `onProgress` gets 0 to 1.
   */
  exportAudio(
    request: AudioExportRequest,
    onProgress: (fraction: number) => void,
  ): Promise<AudioExportDone>;
  cancelAudioExport(): Promise<void>;
  /** Sends to the Eos at `host` over TCP; rejects with "unreachable" when it cannot connect. */
  eosSend(host: string, port: number, messages: EosMessage[]): Promise<EosReport>;
  onFilesDropped(handler: (paths: string[]) => void): () => void;
  /**
   * The `.cuebo` files the system asks Cuebo to open: given at its start, or double-clicked
   * while it runs. Those asked for before the page listened come once it does.
   */
  onProjectsToOpen(handler: (asked: ProjectsToOpen) => void): () => void;
  /** An item of the macOS menu that the page carries out, by its id. */
  onMenuItem(handler: (id: string) => void): () => void;
  /**
   * The keys those items show and take, in the shell's accelerator syntax. Refused with
   * "invalid", and nothing set, for an id or a key the shell does not know.
   */
  setMenuAccelerators(items: readonly MenuKey[]): Promise<void>;
  /** The ticks of the items that show a state; refused with "invalid" for an id without one. */
  setMenuChecked(items: readonly MenuCheck[]): Promise<void>;
  /** Shows Cuebo's log folder in the system's file manager, made first if it is not there. */
  openLogFolder(): Promise<void>;
  /** Writes an error of the page to Cuebo's log, without the user's folder; never refused. */
  logPageError(message: string, stack?: string): Promise<void>;
  /** The handler resolves to true to let the window close. */
  onCloseRequested(handler: () => Promise<boolean>): () => void;
  setWindowTitle(title: string): void;
  fileName(path: string): string;
  /**
   * The address the window's `<video>` plays the file from. Refused with "invalid" for a file
   * that is not a video in `VIDEO_EXTENSIONS` or cannot be opened. A new call for the same slot
   * gives a new address, so the webview does not play what it cached. Opening a project forgets
   * every served video.
   */
  serveVideo(trackId: string, slot: VideoSlot, path: string): Promise<string>;
  unserveVideo(trackId: string, slot: VideoSlot): Promise<void>;
  /** Forgets every served video; for closing a project, or a new one. */
  clearVideos(): Promise<void>;
}

export const MAX_WINDOW_FRAMES = 2 ** 20;

/** What `analyzeMedia` can read, as file extensions in lower case. */
export const AUDIO_EXTENSIONS = ["wav", "mp3", "flac", "m4a", "aac", "ogg"] as const;
/** What the video server plays, in lower case; the shell keeps the same list. */
export const VIDEO_EXTENSIONS = ["mp4", "m4v", "webm", "mov"] as const;
/** What Media 2 and Media 3 take. */
export const SLOT_EXTENSIONS = [...AUDIO_EXTENSIONS, ...VIDEO_EXTENSIONS] as const;

const extensionOf = (path: string) => {
  const name = fileNameOf(path);
  const dot = name.lastIndexOf(".");
  return dot > 0 ? name.slice(dot + 1).toLowerCase() : "";
};

/** By its name: a file the video window can show. */
export function isVideoFile(path: string): boolean {
  return (VIDEO_EXTENSIONS as readonly string[]).includes(extensionOf(path));
}

export function joinPath(folder: string, fileName: string): string {
  const separator = folder.includes("\\") ? "\\" : "/";
  return folder.endsWith(separator) ? `${folder}${fileName}` : `${folder}${separator}${fileName}`;
}

// Only these codes carry text the translated sentence lacks (an OS error, a path).
const CODES_WITH_DETAIL: readonly BackendErrorCode[] = [
  "io",
  "invalid",
  "decode",
  "unsupportedMedia",
  "unreachable",
];

/** The backend's own message when it adds something to the translated sentence, else "". */
export function errorDetail(error: BackendError): string {
  return CODES_WITH_DETAIL.includes(error.code) ? error.message.trim() : "";
}

/** What a backend call threw, as a BackendError: anything else is an "io" error. */
export function toError(reason: unknown): BackendError {
  if (typeof reason === "object" && reason !== null && "code" in reason && "message" in reason) {
    return reason as BackendError;
  }
  // As the desktop backend reads one: the message alone, not "Error: …".
  return { code: "io", message: reason instanceof Error ? reason.message : String(reason) };
}

/** Translated sentence plus detail, joined by one space. */
export function errorText(error: BackendError, sentence: string): string {
  const detail = errorDetail(error);
  return detail ? `${sentence} ${detail}` : sentence;
}

export const SEMICOLON_REFUSED: BackendError = {
  code: "io",
  message: "tables are written with commas or tabs",
};

export function fileNameOf(path: string): string {
  return path.slice(Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\")) + 1);
}
