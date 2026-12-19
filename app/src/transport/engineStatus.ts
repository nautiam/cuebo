import { create } from "zustand";
import type { AudioPort, EngineStatus } from "../backend/port";

/** What the playback engine last said about its device and outputs; null without an engine. */
export const useEngineStatus = create<{
  status: EngineStatus | null;
  /** The device System default last opened for slot 1: its routing is kept under that name. */
  lastOpen: string | null;
}>(() => ({ status: null, lastOpen: null }));

function heard(status: EngineStatus) {
  useEngineStatus.setState(({ lastOpen }) => ({
    status,
    // A device chosen by name that opens is routed under that name: one open before is no clue.
    lastOpen: status.musicSlot?.wanted && status.device ? null : (status.device?.name ?? lastOpen),
  }));
}

export function initEngineStatus(audio: AudioPort | null): () => void {
  useEngineStatus.setState({ status: null, lastOpen: null });
  if (!audio) return () => {};
  let stopped = false;
  // An event may come before the first answer; the answer must not overwrite it.
  let told = false;
  const stop = audio.onStatus((status) => {
    told = true;
    heard(status);
  });
  audio.status().then(
    (status) => {
      if (!stopped && !told) heard(status);
    },
    (reason) => console.error("engine_status", reason),
  );
  return () => {
    stopped = true;
    stop();
  };
}
