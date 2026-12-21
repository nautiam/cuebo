import i18n from "i18next";
import type { Backend, BackendError, ProjectDocument } from "../backend/port";
import { useDocument } from "../document/store";
import { safeFileName } from "../exchange/exportRows";
import { useSettings } from "../settings/store";
import { useSession } from "./session";

const pad = (value: number, width = 2) => String(value).padStart(width, "0");

/** Local date and time as the backup file names carry it: `2026-12-15 21.30.05`. */
export function backupStamp(date: Date): string {
  const day = `${pad(date.getFullYear(), 4)}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`;
  return `${day} ${pad(date.getHours())}.${pad(date.getMinutes())}.${pad(date.getSeconds())}`;
}

export type BackupResult = { ok: true; path: string } | { ok: false; error: BackendError };

function toError(reason: unknown): BackendError {
  if (typeof reason === "object" && reason !== null && "code" in reason && "message" in reason) {
    return reason as BackendError;
  }
  return { code: "io", message: String(reason) };
}

// The backup folder takes only names that are safe on every system, so the name is repaired
// here: a project that cannot be backed up under its own name is backed up under a close one.
const NAME_LIMIT = 80;

function projectName(backend: Backend): string {
  const { path, backupOf } = useSession.getState();
  const untitled = i18n.t("project.untitled");
  const name = path ? backend.fileName(path).replace(/\.cuebo$/i, "") : (backupOf ?? untitled);
  return safeFileName(name, safeFileName(untitled, "Untitled", NAME_LIMIT), NAME_LIMIT);
}

// A copy of a backup has a set of its own: one under its project's name and no file would delete
// that project's backups named before the digits were added.
function backupKey(): string | null {
  const { path, backupOf, backupFile } = useSession.getState();
  return path ?? (backupOf === null ? null : backupFile);
}

/** Copies the open project to the backup folder now and then; never touches the project itself. */
export function createBackups(backend: Backend, now: () => Date = () => new Date()) {
  // The document of the last backup that worked: a backup is not repeated for the same one.
  let lastBackedUp: ProjectDocument | null = null;
  let running: Promise<BackupResult> | null = null;
  // Set after a failure was shown, so that a disk that stays full is not reported every time.
  let reported = false;
  let timer: ReturnType<typeof setInterval> | null = null;

  function attempt(): Promise<BackupResult> {
    const document = useDocument.getState().document;
    const result = (async (): Promise<BackupResult> => {
      try {
        const path = await backend.backupProject(
          projectName(backend),
          backupStamp(now()),
          document,
          backupKey(),
        );
        lastBackedUp = document;
        return { ok: true, path };
      } catch (reason) {
        return { ok: false, error: toError(reason) };
      }
    })();
    running = result.finally(() => {
      running = null;
    });
    return result;
  }

  async function tick(): Promise<void> {
    const { screen } = useSession.getState();
    const { document, dirty } = useDocument.getState();
    const { backupBase } = useSession.getState();
    if (screen !== "project" || running !== null || !dirty) return;
    if (document === lastBackedUp || document === backupBase) return;
    const result = await attempt();
    if (result.ok) {
      reported = false;
      useSession.setState({ backupProblem: null });
    } else if (!reported) {
      reported = true;
      useSession.setState({ backupProblem: result.error });
    }
  }

  /** Back Up Now: whether or not auto backup is on or anything changed. */
  async function runNow(): Promise<BackupResult> {
    if (useSession.getState().screen !== "project") {
      return { ok: false, error: { code: "io", message: "no project is open" } };
    }
    if (running) await running;
    const result = await attempt();
    if (result.ok) {
      reported = false;
      useSession.setState({ backupProblem: null });
    }
    return result;
  }

  function schedule(): void {
    if (timer !== null) clearInterval(timer);
    timer = null;
    const { enabled, intervalMinutes } = useSettings.getState().settings.backup;
    if (enabled) timer = setInterval(() => void tick(), intervalMinutes * 60_000);
  }

  function start(): () => void {
    schedule();
    const unsubscribe = useSettings.subscribe((state, previous) => {
      const next = state.settings.backup;
      const before = previous.settings.backup;
      if (next.enabled !== before.enabled || next.intervalMinutes !== before.intervalMinutes) {
        schedule();
      }
    });
    return () => {
      unsubscribe();
      if (timer !== null) clearInterval(timer);
      timer = null;
    };
  }

  return { start, runNow };
}
