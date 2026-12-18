import { create } from "zustand";

// Show Mode is a lock for a running show: nothing in the document can change
// while it is on. It is off at every start and never saved. This module must
// not import the document store: the store asks `editsLocked()` on every edit.

export type ShowQuestion = "turnOff" | "quit" | "ltc" | "slotMusic";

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
  if (open) return open;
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

/** Changing the LTC on slot 2 or 3 while a show plays asks first; the music is not touched. */
export function askBeforeLtcChange(): Promise<boolean> {
  if (!useShowMode.getState().on || !isPlaying()) return Promise.resolve(true);
  return ask("ltc");
}

/** Turning the music of slot 2 or 3 on or off while a show plays asks first. */
export function askBeforeSlotMusicChange(): Promise<boolean> {
  if (!useShowMode.getState().on || !isPlaying()) return Promise.resolve(true);
  return ask("slotMusic");
}

/** Back to off with no question open (closing a project, tests). */
export function resetShowMode(): void {
  useShowMode.getState().asking?.answer(false);
  open = null;
  useShowMode.setState({ on: false, asking: null });
}
