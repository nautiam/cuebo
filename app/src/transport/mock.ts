import type { EndOfTrack } from "../backend/port";
import { type LoadedTrack, retimes, type Transport, type TransportState } from "./port";

const IDLE_SAMPLE_RATE = 48000;

/** A playhead that moves with a clock and makes no sound. `now` is in milliseconds. */
export function createMockTransport(now: () => number): Transport & { tick(): void } {
  let state: TransportState = {
    status: "stopped",
    trackId: null,
    positionSamples: 0,
    sampleRate: IDLE_SAMPLE_RATE,
    engine: "mock",
    driver: "app",
  };
  let track: LoadedTrack | null = null;
  let returnToStart = false;
  let startedAt = 0;
  let startedFrom = 0;
  let promised: LoadedTrack | null = null;
  let endAction: EndOfTrack = "stop";
  const listeners = new Set<(state: TransportState) => void>();

  const set = (patch: Partial<TransportState>) => {
    const next = { ...state, ...patch };
    const same =
      next.status === state.status &&
      next.trackId === state.trackId &&
      next.positionSamples === state.positionSamples &&
      next.sampleRate === state.sampleRate;
    if (same) return;
    state = next;
    for (const listener of [...listeners]) listener(state);
  };
  // 0 - n, since -n would make a negative zero of no pre-roll.
  const first = () => (track ? 0 - track.preRollSamples : 0);
  const last = () => track?.frames ?? 0;
  const stop = (status: "stopped" | "paused", positionSamples: number) =>
    set({ status, positionSamples: returnToStart ? startedFrom : positionSamples });

  // At the end, as the engine does: stop, or move on to the next track (no return to start).
  const moveOn = (next: LoadedTrack, keepPlaying: boolean) => {
    track = next;
    promised = null;
    startedFrom = first();
    startedAt = now();
    set({
      status: keepPlaying ? "playing" : "stopped",
      trackId: next.id,
      positionSamples: first(),
      sampleRate: next.sampleRate,
    });
  };

  const tick = () => {
    if (state.status !== "playing") return;
    const elapsed = Math.round(((now() - startedAt) * state.sampleRate) / 1000);
    const position = startedFrom + elapsed;
    if (position < last()) {
      set({ positionSamples: position });
      return;
    }
    if (promised && promised.frames > 0) moveOn(promised, endAction === "playNext");
    else stop("stopped", last());
  };

  const transport: Transport & { tick(): void } = {
    getState: () => state,
    subscribe(listener) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    load(next, promise, resume) {
      const retimed = retimes(track, next);
      track = next;
      endAction = (next && promise?.endAction) || "stop";
      promised = endAction === "stop" ? null : (promise?.next ?? null);
      if (retimed) return;
      set({
        status: "stopped",
        trackId: next?.id ?? null,
        positionSamples: first(),
        sampleRate: next?.sampleRate ?? IDLE_SAMPLE_RATE,
      });
      if (!resume) return;
      transport.seek(resume.positionSamples);
      if (resume.play) transport.play();
    },
    play() {
      if (!track || track.frames === 0 || state.status === "playing") return;
      startedFrom = state.positionSamples >= last() ? first() : state.positionSamples;
      startedAt = now();
      set({ status: "playing", positionSamples: startedFrom });
    },
    pause() {
      if (state.status !== "playing") return;
      tick();
      if (state.status === "playing") stop("paused", state.positionSamples);
    },
    seek(positionSamples) {
      if (Number.isNaN(positionSamples)) return;
      const position = Math.min(Math.max(Math.round(positionSamples), first()), last());
      // Moving the playhead while it plays also moves the place a stop returns to.
      startedFrom = position;
      startedAt = now();
      set({ positionSamples: position });
    },
    setReturnToStart(enabled) {
      returnToStart = enabled;
    },
    setNext(next, action) {
      endAction = action;
      promised = action === "stop" ? null : next;
    },
    // A silent clock never chases.
    stopChasing() {},
    tick,
  };
  return transport;
}
