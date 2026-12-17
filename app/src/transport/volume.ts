import { create } from "zustand";
import type { Backend } from "../backend/port";
import { updateSection, useSettings } from "../settings/store";

export const SILENT_DB = -60;
const OSC_TOP = 255;
export const SAVE_VOLUME_AFTER_MS = 500;

const clampOsc = (value: number) => Math.min(OSC_TOP, Math.max(0, value));

// Even steps of dB, so a fader fades evenly to the ear over its whole travel.
export function volumeFromOsc(value: number): number {
  return SILENT_DB + (-SILENT_DB * clampOsc(value)) / OSC_TOP;
}

/** The 0–255 value of a level, unrounded but for float noise, so a step of 1 always moves it. */
function exactOsc(db: number): number {
  const value = ((Math.min(0, Math.max(SILENT_DB, db)) - SILENT_DB) * OSC_TOP) / -SILENT_DB;
  return Math.round(value * 1e6) / 1e6;
}

export function oscFromVolume(db: number): number {
  return Math.round(exactOsc(db));
}

export function formatVolumeDb(db: number): string {
  const shown = Math.round(db * 10) / 10 || 0;
  return Number.isInteger(shown) ? String(shown) : shown.toFixed(1);
}

interface LiveVolume {
  /** Ahead of the settings file, which is written later. */
  db: number | null;
}

export const useLiveVolume = create<LiveVolume>(() => ({ db: null }));

let saveTimer: ReturnType<typeof setTimeout> | null = null;

export function currentVolumeDb(): number {
  return useLiveVolume.getState().db ?? useSettings.getState().settings.audioOutput.volumeDb;
}

function playVolume(db: number, backend: Pick<Backend, "audio">): void {
  useLiveVolume.setState({ db });
  const { timecode } = useSettings.getState().settings;
  backend.audio?.setLevels({
    volumeDb: db,
    ltcLevelDb: timecode.ltc.levelDb,
    ltcMuted: timecode.ltc.muted,
  });
}

export function resetLiveVolume(): void {
  if (saveTimer !== null) clearTimeout(saveTimer);
  saveTimer = null;
  useLiveVolume.setState({ db: null });
}

// Before a save that changes the levels, which the shell sends the engine from the file: one
// write with both, as two would have the engine hear the old LTC between them.
export function stageVolume(): void {
  if (saveTimer !== null) clearTimeout(saveTimer);
  saveTimer = null;
  const { db } = useLiveVolume.getState();
  if (db === null) return;
  const { settings } = useSettings.getState();
  if (db !== settings.audioOutput.volumeDb) {
    useSettings.setState({
      settings: { ...settings, audioOutput: { ...settings.audioOutput, volumeDb: db } },
    });
  }
  useLiveVolume.setState({ db: null });
}

export function saveVolume(): void {
  if (saveTimer !== null) clearTimeout(saveTimer);
  saveTimer = null;
  const { db } = useLiveVolume.getState();
  if (db === null) return;
  // The settings first: cleared before, OUT would read the old file's level for a moment.
  if (db !== useSettings.getState().settings.audioOutput.volumeDb) {
    void updateSection("audioOutput", { volumeDb: db });
  }
  useLiveVolume.setState({ db: null });
}

// A fader sends many messages a second: the file is written once they stop.
function volumeFromRemote(db: number, backend: Pick<Backend, "audio">): void {
  playVolume(db, backend);
  if (saveTimer !== null) clearTimeout(saveTimer);
  saveTimer = setTimeout(saveVolume, SAVE_VOLUME_AFTER_MS);
}

export function setVolumeFromOsc(value: number, backend: Pick<Backend, "audio">): void {
  if (!Number.isFinite(value)) return;
  volumeFromRemote(volumeFromOsc(value), backend);
}

export function adjustVolumeFromOsc(step: number, backend: Pick<Backend, "audio">): void {
  if (!Number.isFinite(step)) return;
  volumeFromRemote(volumeFromOsc(clampOsc(exactOsc(currentVolumeDb()) + step)), backend);
}
