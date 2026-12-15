import type { LoadedTrack, Transport, TransportState } from "./port";

const IDLE_SAMPLE_RATE = 48000;

/** A playhead that moves with a clock and makes no sound. `now` is in milliseconds. */
export function createMockTransport(now: () => number): Transport & { tick(): void } {
  let state: TransportState = {
    status: "stopped",
    trackId: null,
    positionSamples: 0,
    sampleRate: IDLE_SAMPLE_RATE,
    engine: "mock",
  };
  let track: LoadedTrack | null = null;
  let returnToStart = false;
  let startedAt = 0;
  let startedFrom = 0;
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

  const tick = () => {
    if (state.status !== "playing") return;
    const elapsed = Math.round(((now() - startedAt) * state.sampleRate) / 1000);
    const position = startedFrom + elapsed;
    if (position >= last()) stop("stopped", last());
    else set({ positionSamples: position });
  };

  return {
    getState: () => state,
    subscribe(listener) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    load(next) {
      track = next;
      set({
        status: "stopped",
        trackId: next?.id ?? null,
        positionSamples: first(),
        sampleRate: next?.sampleRate ?? IDLE_SAMPLE_RATE,
      });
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
    tick,
  };
}
