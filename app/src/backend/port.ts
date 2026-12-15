export type FrameRate = "24" | "25" | "29.97" | "30";
export type Language = "en" | "vi";
export type MediaSlot = "main" | "aux1" | "aux2";

export interface MediaRef {
  relativePath: string | null;
  absolutePath: string;
}

export interface Track {
  id: string;
  name: string;
  color: string;
  media: Record<MediaSlot, MediaRef | null>;
  frameRate: FrameRate;
  offsetFrames: number;
  preRollSeconds: number;
}

export interface CueType {
  id: string;
  name: string;
  color: string;
  hidden: boolean;
  locked: boolean;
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
}

export interface ProjectDocument {
  tracks: Track[];
  cueTypes: CueType[];
  cues: Cue[];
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
}

export interface MediaAnalysis {
  sampleRate: number;
  channels: number;
  frames: number;
  framesPerBucket: number;
  min: Float32Array;
  max: Float32Array;
}

export interface Settings {
  language: Language | null;
  recentProjects: string[];
  trackDefaults: { frameRate: FrameRate; preRollSeconds: number };
  returnToStartOnStop: boolean;
}

export const DEFAULT_SETTINGS: Settings = {
  language: null,
  recentProjects: [],
  trackDefaults: { frameRate: "30", preRollSeconds: 0 },
  returnToStartOnStop: false,
};

export type BackendErrorCode =
  | "io"
  | "notAProject"
  | "newerVersion"
  | "invalid"
  | "unsupportedMedia"
  | "decode"
  | "cancelled"
  | "exists";

export interface BackendError {
  code: BackendErrorCode;
  message: string;
}

export interface Backend {
  openProject(path: string): Promise<OpenedProject>;
  /** With "create", a file already at `path` is left alone and the call fails with `exists`. */
  saveProject(path: string, project: ProjectDocument, mode?: "replace" | "create"): Promise<void>;
  analyzeMedia(path: string): Promise<MediaAnalysis>;
  loadSettings(): Promise<Settings>;
  saveSettings(settings: Settings): Promise<void>;
  pickProjectToOpen(): Promise<string | null>;
  pickProjectSavePath(suggestedName: string): Promise<string | null>;
  pickMediaFiles(): Promise<string[]>;
  onFilesDropped(handler: (paths: string[]) => void): () => void;
  /** The handler resolves to true to let the window close. */
  onCloseRequested(handler: () => Promise<boolean>): () => void;
  setWindowTitle(title: string): void;
  fileName(path: string): string;
}

/** What `analyzeMedia` can read, as file extensions in lower case. */
export const AUDIO_EXTENSIONS = ["wav", "mp3", "flac", "m4a", "aac", "ogg"] as const;

export function fileNameOf(path: string): string {
  return path.slice(Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\")) + 1);
}
