import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type {
  EngineTransportState,
  FrameRate,
  NotesOverlaySettings,
  VideoSettings,
} from "../backend/port";

/** What the video window shows. Only the fields its picture and overlays need, never the project. */
export interface VideoFeed {
  trackId: string | null;
  video: {
    url: string;
    name: string;
    offsetSeconds: number;
    missing: boolean;
    refused: boolean;
  } | null;
  /** 0 while the music's length is not known. */
  trackSeconds: number;
  frameRate: FrameRate;
  offsetFrames: number;
  cues: FeedCue[];
  cueTypes: { id: string; color: string }[];
  notesOverlay: NotesOverlaySettings;
  windowOverlay: VideoSettings["windowOverlay"];
  language: string;
}

export interface FeedCue {
  id: string;
  frame: number;
  typeId: string;
  label: string;
  number: string | null;
  note: string;
}

export interface Monitor {
  name: string;
  x: number;
  y: number;
  width: number;
  height: number;
  primary: boolean;
}

export interface VideoWindowState {
  feed: VideoFeed | null;
  /** The engine's last transport report; null before its first. */
  transport: EngineTransportState | null;
  fullscreen: boolean;
}

/** The main window's side: opening the video window and telling it what to show. */
export interface VideoWindowControl {
  open(): Promise<void>;
  close(): Promise<void>;
  monitors(): Promise<Monitor[]>;
  sendFeed(feed: VideoFeed): Promise<void>;
  onWindow(handler: (open: boolean) => void): () => void;
}

/** The video window's own side: it only reads. */
export interface VideoWindowSource {
  state(): Promise<VideoWindowState>;
  onFeed(handler: (feed: VideoFeed) => void): () => void;
  onTransport(handler: (state: EngineTransportState) => void): () => void;
  /** The window left or took full screen on its own, as by the system's button. */
  onFullscreen(handler: (fullscreen: boolean) => void): () => void;
  setFullscreen(fullscreen: boolean): Promise<boolean>;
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

export const tauriControl: VideoWindowControl = {
  open: () => invoke("video_window_open"),
  close: () => invoke("video_window_close"),
  monitors: () => invoke<Monitor[]>("video_monitors"),
  sendFeed: (feed) => invoke("video_window_feed", { feed }),
  onWindow: (handler) =>
    subscribe<{ open: boolean }>("video://window", ({ open }) => handler(open)),
};

export const tauriSource: VideoWindowSource = {
  state: () => invoke<VideoWindowState>("video_window_state"),
  onFeed: (handler) => subscribe("video://cues", handler),
  onTransport: (handler) => subscribe("transport://state", handler),
  onFullscreen: (handler) => subscribe("video://fullscreen", handler),
  setFullscreen: (fullscreen) => invoke<boolean>("video_window_set_fullscreen", { fullscreen }),
};

/** Null in a plain browser: there is no second window there. */
export function getVideoWindowControl(): VideoWindowControl | null {
  return isTauri() ? tauriControl : null;
}
