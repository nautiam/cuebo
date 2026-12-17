import { useEffect } from "react";
import { create } from "zustand";
import type { AudioPort, SlotLevels } from "../backend/port";
import { useServices } from "../services";

/** The engine's last report; `seq` goes up with each, so a listener can tell a new one. */
export const useMeterFeed = create<{ slots: SlotLevels[]; seq: number }>(() => ({
  slots: [],
  seq: 0,
}));

const RETRY_MS = 1000;
const MAX_RETRIES = 5;

let viewers = 0;
let watching = false;
let engine: AudioPort | null = null;
let stopListening: (() => void) | null = null;
let failures = 0;
let retry: ReturnType<typeof setTimeout> | null = null;

// One stream for every strip shown: on while one is, off when none is or the window is hidden.
function sync(): void {
  const want = engine !== null && viewers > 0 && !document.hidden;
  if (want === watching || !engine) return;
  watching = want;
  const asked = engine;
  asked.watchMeters(want).then(
    () => {
      failures = 0;
    },
    (reason) => {
      console.error("meter_watch", reason);
      if (engine !== asked || watching !== want) return;
      // Refused: the shell is still as it was, so the next sync asks again.
      watching = !want;
      if (failures < MAX_RETRIES && retry === null) {
        retry = setTimeout(
          () => {
            retry = null;
            sync();
          },
          RETRY_MS * 2 ** failures,
        );
      }
      failures += 1;
    },
  );
}

function attach(audio: AudioPort): void {
  engine = audio;
  stopListening = audio.onMeters((slots) =>
    useMeterFeed.setState((state) => ({ slots, seq: state.seq + 1 })),
  );
  document.addEventListener("visibilitychange", sync);
}

function detach(): void {
  stopListening?.();
  stopListening = null;
  document.removeEventListener("visibilitychange", sync);
  engine = null;
  watching = false;
  failures = 0;
  if (retry !== null) clearTimeout(retry);
  retry = null;
  useMeterFeed.setState((state) => ({ slots: [], seq: state.seq + 1 }));
}

/** Keeps the engine sending levels while the calling strip is shown. */
export function useMeters(): void {
  const { backend } = useServices();
  const audio = backend.audio;
  useEffect(() => {
    if (!audio) return;
    if (engine !== audio) {
      if (engine) detach();
      attach(audio);
    }
    viewers += 1;
    sync();
    return () => {
      viewers -= 1;
      sync();
      if (viewers === 0) detach();
    };
  }, [audio]);
}
