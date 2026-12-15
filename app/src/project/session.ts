import { create } from "zustand";
import type { BackendError } from "../backend/port";

export type UnsavedAnswer = "save" | "discard" | "cancel";

export type Notice =
  | { kind: "open" | "save"; name: string; path: string; error: BackendError }
  | { kind: "template"; name: string; error: BackendError }
  | { kind: "skipped"; count: number }
  | { kind: "info"; key: string; values?: Record<string, unknown> };

interface SessionState {
  screen: "start" | "project";
  path: string | null;
  // Paths the project file named but that were not found at open. Kept by path, not by track,
  // so undo cannot bring one back as readable: only a file the user picks is ever opened.
  unverifiedPaths: string[];
  notice: Notice | null;
  unsaved: { name: string; answer: (answer: UnsavedAnswer) => void } | null;
  trustPath(path: string): void;
}

export const useSession = create<SessionState>((set, get) => ({
  screen: "start",
  path: null,
  unverifiedPaths: [],
  notice: null,
  unsaved: null,
  trustPath: (path) =>
    set({ unverifiedPaths: get().unverifiedPaths.filter((other) => other !== path) }),
}));
