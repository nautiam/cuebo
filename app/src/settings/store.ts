import { create } from "zustand";
import { type Backend, DEFAULT_SETTINGS, type Settings } from "../backend/port";

interface SettingsState {
  settings: Settings;
  /** The settings file could not be read; defaults are in use. */
  loadFailed: boolean;
  saveFailed: boolean;
}

export const useSettings = create<SettingsState>(() => ({
  settings: structuredClone(DEFAULT_SETTINGS),
  loadFailed: false,
  saveFailed: false,
}));

let backend: Backend | null = null;

export async function initSettings(target: Backend): Promise<Settings> {
  backend = target;
  try {
    const settings = await target.loadSettings();
    useSettings.setState({ settings, loadFailed: false, saveFailed: false });
  } catch {
    useSettings.setState({
      settings: structuredClone(DEFAULT_SETTINGS),
      loadFailed: true,
      saveFailed: false,
    });
  }
  return useSettings.getState().settings;
}

type Section =
  | "tracks"
  | "cues"
  | "layout"
  | "backup"
  | "shortcuts"
  | "audioOutput"
  | "timecode"
  | "timecodeIn"
  | "osc"
  | "video"
  | "exchange";

let writing: Promise<void> | null = null;
let queued: { settings: Settings; done: Promise<void> } | null = null;

async function write(settings: Settings): Promise<void> {
  try {
    await backend?.saveSettings(settings);
    useSettings.setState({ saveFailed: false });
  } catch {
    useSettings.setState({ saveFailed: true });
  }
}

// One write at a time: a save made while another runs waits, and saves made meanwhile share
// one write of the newest value, so an older value can never land last.
function save(settings: Settings): Promise<void> {
  if (queued) {
    queued.settings = settings;
    return queued.done;
  }
  if (!writing) {
    writing = write(settings).finally(() => {
      writing = null;
    });
    return writing;
  }
  const previous = writing;
  const next: { settings: Settings; done: Promise<void> } = {
    settings,
    done: previous.then(() => {
      queued = null;
      writing = write(next.settings).finally(() => {
        writing = null;
      });
      return writing;
    }),
  };
  queued = next;
  return next.done;
}

/** Applies at once and writes to disk; there is no Save button. */
export function updateSettings(patch: Partial<Settings>): Promise<void> {
  const settings = { ...useSettings.getState().settings, ...patch };
  useSettings.setState({ settings });
  return save(settings);
}

export function updateSection<K extends Section>(
  key: K,
  patch: Partial<Settings[K]>,
): Promise<void> {
  const current = useSettings.getState().settings[key];
  return updateSettings({ [key]: { ...current, ...patch } } as Partial<Settings>);
}
