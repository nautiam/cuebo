import { create } from "zustand";

// Show Mode is a lock for a running show: nothing in the document can change
// while it is on. It is off at every start and never saved. This module must
// not import the document store: the store asks `editsLocked()` on every edit.

/** What changes on slot 2 or 3 that plays music: the engine treats each differently. */
export type SlotChange =
  "music" | "enabled" | "device" | "deviceOff" | "deviceOn" | "channel" | "delay";

export type ShowQuestion =
  | "turnOff"
  | "quit"
  | "openFile"
  | "ltc"
  | "slotMusic"
  | "slotEnabled"
  | "slotDevice"
  | "slotDeviceOff"
  | "slotDeviceOn"
  | "slotChannel"
  | "slotDelay";

const SLOT_QUESTIONS: Record<SlotChange, ShowQuestion> = {
  music: "slotMusic",
  enabled: "slotEnabled",
  device: "slotDevice",
  deviceOff: "slotDeviceOff",
  deviceOn: "slotDeviceOn",
  channel: "slotChannel",
  delay: "slotDelay",
};

interface Asking {
  kind: ShowQuestion;
  answer(ok: boolean): void;
}

interface ShowModeState {
  on: boolean;
  /** The question on screen, or null. */
  asking: Asking | null;
}

export const useShowMode = create<ShowModeState>(() => ({ on: false, asking: null }));

let isPlaying: () => boolean = () => false;
let open: Promise<boolean> | null = null;

/** Tells Show Mode how to know a song is playing; returns a function that stops it. */
export function watchPlayback(playing: () => boolean): () => void {
  isPlaying = playing;
  return () => {
    if (isPlaying === playing) isPlaying = () => false;
  };
}

export function editsLocked(): boolean {
  return useShowMode.getState().on;
}

function ask(kind: ShowQuestion): Promise<boolean> {
  // Another question's answer must not release this one: Open must not also quit.
  if (open) return useShowMode.getState().asking?.kind === kind ? open : Promise.resolve(false);
  const question = new Promise<boolean>((resolve) => {
    const answer = (ok: boolean) => {
      open = null;
      useShowMode.setState({ asking: null });
      resolve(ok);
    };
    useShowMode.setState({ asking: { kind, answer } });
  });
  open = question;
  return question;
}

/** Resolves false when the person cancels turning it off while playing. */
export async function setShowMode(on: boolean): Promise<boolean> {
  const state = useShowMode.getState();
  if (state.on === on) return true;
  if (!on && isPlaying() && !(await ask("turnOff"))) return false;
  useShowMode.setState({ on });
  return true;
}

/** Resolves false when the person does not want to quit in the middle of a show. */
export function askBeforeQuit(): Promise<boolean> {
  if (!useShowMode.getState().on || !isPlaying()) return Promise.resolve(true);
  return ask("quit");
}

/** A file opened from the system would replace the show: asked in Show Mode, playing or not. */
export function askBeforeOpenFile(): Promise<boolean> {
  if (!useShowMode.getState().on) return Promise.resolve(true);
  return ask("openFile");
}

/** Changing the LTC on slot 2 or 3 while a show plays asks first; the music is not touched. */
export function askBeforeLtcChange(): Promise<boolean> {
  if (!useShowMode.getState().on || !isPlaying()) return Promise.resolve(true);
  return ask("ltc");
}

/** Changing slot 2 or 3 while a show plays asks first when the change moves its music. */
export function askBeforeSlotMusicChange(change: SlotChange): Promise<boolean> {
  if (!useShowMode.getState().on || !isPlaying()) return Promise.resolve(true);
  return ask(SLOT_QUESTIONS[change]);
}

/** Back to off with no question open (closing a project, tests). */
export function resetShowMode(): void {
  useShowMode.getState().asking?.answer(false);
  open = null;
  useShowMode.setState({ on: false, asking: null });
}
