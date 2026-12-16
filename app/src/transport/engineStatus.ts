import { create } from "zustand";
import type { AudioPort, EngineStatus } from "../backend/port";

/** What the playback engine last said about its device and outputs; null without an engine. */
export const useEngineStatus = create<{ status: EngineStatus | null }>(() => ({ status: null }));

export function initEngineStatus(audio: AudioPort | null): () => void {
  useEngineStatus.setState({ status: null });
  if (!audio) return () => {};
  let stopped = false;
  // An event may come before the first answer; the answer must not overwrite it.
  let heard = false;
  const stop = audio.onStatus((status) => {
    heard = true;
    useEngineStatus.setState({ status });
  });
  audio.status().then(
    (status) => {
      if (!stopped && !heard) useEngineStatus.setState({ status });
    },
    (reason) => console.error("engine_status", reason),
  );
  return () => {
    stopped = true;
    stop();
  };
}
