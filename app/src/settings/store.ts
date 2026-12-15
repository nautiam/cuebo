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

/** Applies at once and writes to disk; there is no Save button. */
export async function updateSettings(patch: Partial<Settings>): Promise<void> {
  const settings = { ...useSettings.getState().settings, ...patch };
  useSettings.setState({ settings });
  try {
    await backend?.saveSettings(settings);
    useSettings.setState({ saveFailed: false });
  } catch {
    useSettings.setState({ saveFailed: true });
  }
}
