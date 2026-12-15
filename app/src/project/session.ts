import { create } from "zustand";
import type { BackendError, MediaStatus } from "../backend/port";

export type UnsavedAnswer = "save" | "discard" | "cancel";

export type Notice =
  | { kind: "open" | "save"; name: string; path: string; error: BackendError }
  | { kind: "skipped"; count: number };

interface SessionState {
  screen: "start" | "project";
  path: string | null;
  /** Media slots whose file was not found when the project was opened. */
  missingMedia: MediaStatus[];
  notice: Notice | null;
  unsaved: { name: string; answer: (answer: UnsavedAnswer) => void } | null;
  clearMissing(trackId: string): void;
}

export const useSession = create<SessionState>((set, get) => ({
  screen: "start",
  path: null,
  missingMedia: [],
  notice: null,
  unsaved: null,
  clearMissing: (trackId) =>
    set({ missingMedia: get().missingMedia.filter((media) => media.trackId !== trackId) }),
}));
