import { create } from "zustand";
import type { BackendError, ProjectDocument } from "../backend/port";

export type UnsavedAnswer = "save" | "discard" | "cancel";
export type ChangedAnswer = "overwrite" | "saveAs" | "cancel";

export type Notice =
  | { kind: "open" | "save"; name: string; path: string; error: BackendError }
  | { kind: "template"; name: string; error: BackendError }
  | { kind: "skipped"; count: number }
  | { kind: "info"; key: string; values?: Record<string, unknown> };

interface SessionState {
  screen: "start" | "project";
  path: string | null;
  /** The file's stamp as last opened or saved, to tell if another program wrote it since. */
  stamp: string | null;
  /** The project's name while the open document is an unsaved copy of one of its backups. */
  backupOf: string | null;
  /** The backup file that copy was opened from, while `backupOf` is set. */
  backupFile: string | null;
  /** The document as it was opened from a backup: the same as that backup until it is edited. */
  backupBase: ProjectDocument | null;
  /** The last automatic backup that failed, until one works again or it is dismissed. */
  backupProblem: BackendError | null;
  // Paths the project file named but that were not found at open. Kept by path, not by track,
  // so undo cannot bring one back as readable: only a file the user picks is ever opened.
  unverifiedPaths: string[];
  notice: Notice | null;
  unsaved: { name: string; answer: (answer: UnsavedAnswer) => void } | null;
  changed: { name: string; answer: (answer: ChangedAnswer) => void } | null;
  trustPath(path: string): void;
}

export const useSession = create<SessionState>((set, get) => ({
  screen: "start",
  path: null,
  stamp: null,
  backupOf: null,
  backupFile: null,
  backupBase: null,
  backupProblem: null,
  unverifiedPaths: [],
  notice: null,
  unsaved: null,
  changed: null,
  trustPath: (path) =>
    set({ unverifiedPaths: get().unverifiedPaths.filter((other) => other !== path) }),
}));
