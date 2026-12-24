import i18n from "i18next";
import { type Backend, type OpenedProject, type ProjectsToOpen, toError } from "../backend/port";
import { addTemplateTypes } from "../document/cueTypes";
import { newProject } from "../document/defaults";
import { useDocument } from "../document/store";
import { oscDestinationsOf } from "../osc/warning";
import { closeDialogs } from "../panels/ui";
import { updateSettings, useSettings } from "../settings/store";
import { askBeforeOpenFile, askBeforeQuit, editsLocked, useShowMode } from "../show/showMode";
import { forgetVideoDurations } from "../timeline/videoDuration";
import { clearVideoSources, replacingVideos } from "../video/sources";
import { addTracksFromFiles } from "./addFiles";
import { clearMediaCache } from "./mediaCache";
import { type ChangedAnswer, type Notice, type UnsavedAnswer, useSession } from "./session";

const EXTENSION = ".cuebo";
const MAX_RECENT = 10;
const APP_NAME = "Cuebo";

function unresolvedPaths(opened: OpenedProject): string[] {
  const paths = new Set<string>();
  for (const status of opened.media) {
    if (status.resolvedPath !== null) continue;
    const track = opened.project.tracks.find((candidate) => candidate.id === status.trackId);
    const path = track?.media[status.slot]?.absolutePath;
    if (path) paths.add(path);
  }
  return [...paths];
}

export type Lifecycle = ReturnType<typeof createLifecycle>;

/** The only place that opens and saves projects; panels call these, never the backend. */
// A project from someone else may send OSC: with Send OSC on, say where, as it opens.
function sendsOscNotice(): Notice | null {
  const names = oscDestinationsOf(
    useDocument.getState().document,
    useSettings.getState().settings.osc,
  );
  return names === null ? null : { kind: "info", key: "osc.sendsTo", values: { names } };
}

export function createLifecycle(backend: Backend) {
  let pendingAnswer: Promise<boolean> | null = null;
  // Opens, new projects, closes, quits and the changed-file question under way: one answer
  // must not release two of them.
  let acting = 0;
  // A file not opened while acting: the action that ends may clear the notice that says so.
  let dropped: string | null = null;
  let writing = 0;
  // Raised as another document replaces this one: a save still running must not mark it saved.
  let generation = 0;

  const displayName = () => {
    const path = useSession.getState().path;
    const { backupOf } = useSession.getState();
    return path ? backend.fileName(path) : (backupOf ?? i18n.t("project.untitled"));
  };

  const fail = (kind: "open" | "save", path: string, reason: unknown) => {
    useSession.setState({
      notice: { kind, name: backend.fileName(path), path, error: toError(reason) },
    });
    return false;
  };

  const info = (key: string, values: Record<string, unknown>) =>
    useSession.setState({ notice: { kind: "info", key, values } });

  function acts<A extends unknown[]>(run: (...args: A) => Promise<boolean>) {
    return async (...args: A): Promise<boolean> => {
      acting += 1;
      try {
        return await run(...args);
      } finally {
        acting -= 1;
        if (acting === 0 && dropped !== null) {
          if (useSession.getState().notice === null) info("project.openBusy", { name: dropped });
          dropped = null;
        }
      }
    };
  }

  const addRecent = (...paths: string[]) => {
    const others = useSettings
      .getState()
      .settings.recentProjects.filter((path) => !paths.includes(path));
    return updateSettings({ recentProjects: [...paths, ...others].slice(0, MAX_RECENT) });
  };

  // `changed` is thrown, not shown: only the caller knows if someone is there to answer.
  async function write(
    path: string,
    mode: "replace" | "create" = "replace",
    expectedStamp?: string,
  ): Promise<boolean> {
    const document = useDocument.getState().document;
    const written = generation;
    writing += 1;
    try {
      let stamp: string | null;
      try {
        stamp = await backend.saveProject(path, document, mode, expectedStamp);
      } catch (reason) {
        const { code } = toError(reason);
        if ((mode === "create" && code === "exists") || code === "changed") throw reason;
        return fail("save", path, reason);
      }
      if (written !== generation) {
        // The project open by now stays the newest.
        const open = useSession.getState().path;
        await (open === null || open === path ? addRecent(path) : addRecent(open, path));
        return true;
      }
      // Edits made while the file was being written stay unsaved.
      useDocument.getState().markSaved(document);
      useSession.setState({ path, stamp, backupOf: null, backupBase: null, notice: null });
      await addRecent(path);
      return true;
    } finally {
      writing -= 1;
    }
  }

  async function saveAs(): Promise<boolean> {
    const current = useSession.getState().path;
    const suggested = current ? backend.fileName(current) : `${displayName()}${EXTENSION}`;
    const picked = await backend.pickProjectSavePath(suggested);
    if (!picked) return false;
    if (picked.toLowerCase().endsWith(EXTENSION)) return write(picked);
    // The dialog asked about replacing the name as typed, not the name with the extension added:
    // if that file exists, show the dialog again with the full name so it asks.
    const path = `${picked}${EXTENSION}`;
    try {
      return await write(path, "create");
    } catch {
      const confirmed = await backend.pickProjectSavePath(path);
      if (!confirmed) return false;
      return write(confirmed.toLowerCase().endsWith(EXTENSION) ? confirmed : path);
    }
  }

  // Acting: a file opened while it is asked would be what Overwrite writes over this one.
  const askChanged = acts(async (path: string): Promise<boolean> => {
    // One question at a time: a second would leave the first unanswered, and a quit waiting on it.
    if (useSession.getState().changed) return false;
    const answer = await new Promise<ChangedAnswer>((resolve) => {
      useSession.setState({ changed: { name: backend.fileName(path), answer: resolve } });
    });
    useSession.setState({ changed: null });
    if (answer === "overwrite") return write(path);
    return answer === "saveAs" ? saveAs() : false;
  });

  async function save(): Promise<boolean> {
    const { path, stamp } = useSession.getState();
    if (!path) return saveAs();
    try {
      return await write(path, "replace", stamp ?? undefined);
    } catch (reason) {
      if (toError(reason).code !== "changed") throw reason;
      return askChanged(path);
    }
  }

  /** Never asks: a save from another program has nobody at the screen to answer. */
  function saveInPlace(): Promise<boolean> | "noFile" | "busy" {
    const { path, stamp } = useSession.getState();
    if (!path) return "noFile";
    if (writing > 0) return "busy";
    return write(path, "replace", stamp ?? undefined).catch((reason: unknown) => {
      if (toError(reason).code !== "changed") throw reason;
      return fail("save", path, reason);
    });
  }

  /** Resolves to true when the current document may be thrown away. */
  function confirmDiscard(): Promise<boolean> {
    if (useSession.getState().screen !== "project" || !useDocument.getState().dirty) {
      return Promise.resolve(true);
    }
    pendingAnswer ??= new Promise<UnsavedAnswer>((resolve) => {
      useSession.setState({ unsaved: { name: displayName(), answer: resolve } });
    })
      .then((answer) => {
        useSession.setState({ unsaved: null });
        if (answer === "cancel") return false;
        return answer === "discard" ? true : save();
      })
      .finally(() => {
        pendingAnswer = null;
      });
    return pendingAnswer;
  }

  // The shell forgets on its own only when a project opens. Waited for, so that it cannot
  // forget a video of the next project served meanwhile; a failure stops nothing.
  async function forgetVideos(): Promise<void> {
    try {
      await replacingVideos(() => backend.clearVideos());
    } catch (reason) {
      console.error("video_clear", reason);
    }
  }

  /** Without a template, the project starts with the default cue types. */
  async function startNew(template?: string): Promise<boolean> {
    if (!(await confirmDiscard())) return false;
    const newId = () => crypto.randomUUID();
    let document = newProject(newId);
    if (template !== undefined) {
      try {
        const types = await backend.loadTemplate(template);
        document = addTemplateTypes({ ...document, cueTypes: [] }, types, newId).doc;
      } catch (reason) {
        useSession.setState({
          notice: { kind: "template", name: template, error: toError(reason) },
        });
        return false;
      }
    }
    await forgetVideos();
    clearMediaCache();
    clearVideoSources();
    forgetVideoDurations();
    generation += 1;
    useDocument.getState().reset(document, true);
    useSession.setState({
      screen: "project",
      path: null,
      stamp: null,
      backupOf: null,
      backupBase: null,
      unverifiedPaths: [],
      notice: null,
    });
    return true;
  }

  async function openProject(path?: string): Promise<boolean> {
    if (!(await confirmDiscard())) return false;
    const target = path ?? (await backend.pickProjectToOpen());
    if (!target) return false;
    let opened: OpenedProject;
    try {
      // Opening clears the shell's table too.
      opened = await replacingVideos(() => backend.openProject(target));
    } catch (reason) {
      return fail("open", target, reason);
    }
    closeDialogs();
    clearMediaCache();
    clearVideoSources();
    forgetVideoDurations();
    // A backup is not the project: it opens as a copy that was never saved, to be saved elsewhere.
    const isBackup = opened.backupOf !== null;
    generation += 1;
    useDocument.getState().reset(opened.project, !isBackup);
    useSession.setState({
      screen: "project",
      path: isBackup ? null : opened.path,
      stamp: isBackup ? null : opened.stamp,
      backupOf: opened.backupOf,
      backupFile: isBackup ? opened.path : null,
      backupBase: isBackup ? useDocument.getState().document : null,
      unverifiedPaths: unresolvedPaths(opened),
      notice: sendsOscNotice(),
    });
    if (!isBackup) await addRecent(opened.path);
    return true;
  }

  // Only from the system: Open… in the menu does not ask about Show Mode.
  function openAsked({ paths, unreadable }: ProjectsToOpen): void {
    const [first] = paths;
    if (first === undefined) {
      const [name] = unreadable;
      if (name !== undefined) info("project.notUnicode", { name: backend.fileName(name) });
      return;
    }
    const name = backend.fileName(first);
    if (acting > 0 || useShowMode.getState().asking) {
      info("project.openBusy", { name });
      if (acting > 0) dropped = name;
      return;
    }
    const others = paths.length - 1 + unreadable.length;
    void acts(async () => {
      if (!(await askBeforeOpenFile()) || !(await openProject(first))) return false;
      // A failure or the OSC warning matters more and stays.
      if (others > 0 && useSession.getState().notice === null) {
        info("project.othersNotOpened", { name, count: others });
      }
      return true;
    })();
  }

  async function closeToStart(): Promise<boolean> {
    if (!(await confirmDiscard())) return false;
    await forgetVideos();
    clearMediaCache();
    clearVideoSources();
    forgetVideoDurations();
    generation += 1;
    useDocument.getState().reset(
      newProject(() => crypto.randomUUID()),
      true,
    );
    useSession.setState({
      screen: "start",
      path: null,
      stamp: null,
      backupOf: null,
      backupBase: null,
      unverifiedPaths: [],
      notice: null,
    });
    return true;
  }

  async function removeRecent(path: string): Promise<void> {
    const recentProjects = useSettings.getState().settings.recentProjects.filter((p) => p !== path);
    const notice = useSession.getState().notice;
    if (notice && "path" in notice && notice.path === path) useSession.setState({ notice: null });
    await updateSettings({ recentProjects });
  }

  function updateTitle(): void {
    const { screen } = useSession.getState();
    const mark = useDocument.getState().dirty ? "• " : "";
    backend.setWindowTitle(screen === "start" ? APP_NAME : `${mark}${displayName()} — ${APP_NAME}`);
  }

  /** Wires the window title and the close button. Returns the undo of that. */
  function start(): () => void {
    const stops = [
      useSession.subscribe(updateTitle),
      useDocument.subscribe(updateTitle),
      // Quitting in the middle of a show is asked about before anything is saved.
      backend.onCloseRequested(acts(async () => (await askBeforeQuit()) && confirmDiscard())),
      backend.onFilesDropped((paths) => {
        if (useSession.getState().screen === "project" && !editsLocked()) addTracksFromFiles(paths);
      }),
      backend.onProjectsToOpen(openAsked),
    ];
    updateTitle();
    return () => {
      for (const stop of stops) stop();
    };
  }

  return {
    newProject: acts(startNew),
    openProject: acts(openProject),
    save,
    saveInPlace,
    saveAs,
    closeToStart: acts(closeToStart),
    removeRecent,
    dismissNotice: () => useSession.setState({ notice: null }),
    start,
  };
}
