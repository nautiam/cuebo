import type {
  AudioPort,
  EndOfTrack,
  EngineStatus,
  EngineTrack,
  EngineTransportState,
  TransportDriver,
} from "../backend/port";
import { updateSection, useSettings } from "../settings/store";
import { useEngineStatus } from "./engineStatus";
import {
  type LoadedTrack,
  MAX_PROMISED_TRACKS,
  newLength,
  retimes,
  type Transport,
  type TransportState,
} from "./port";

const IDLE_SAMPLE_RATE = 48000;

const MEDIA_FIELDS = ["problem", "mediaProblem"] as const;

const sameProblem = (
  a: EngineStatus["problem"] | undefined,
  b: EngineStatus["problem"] | undefined,
) => a?.code === b?.code && a?.message === b?.message && a?.reason === b?.reason;

const engineOf = (status: EngineStatus | null): TransportState["engine"] =>
  status?.device ? "audio" : "none";

const engineTrack = (track: LoadedTrack): EngineTrack => ({
  id: track.id,
  mediaPath: track.mediaPath,
  sampleRate: track.sampleRate,
  frames: track.frames,
  preRollSamples: track.preRollSamples,
  frameRate: track.frameRate,
  offsetFrames: track.offsetFrames,
  ltcChannels: track.ltcChannels,
  mainGainDb: track.mainGainDb,
  aux: track.aux,
});

// The engine stops chasing by itself; the setting follows, so a later save does not chase again.
const saveFollow = () => {
  if (useSettings.getState().settings.timecodeIn.mode === "chase") {
    void updateSection("timecodeIn", { mode: "follow" });
  }
};

const sameTrack = (a: EngineTrack | null, b: EngineTrack | null) =>
  a === b || (a !== null && b !== null && JSON.stringify(a) === JSON.stringify(b));

/**
 * The playhead of the playback engine. The state answers at once from what was asked; the
 * engine's events then confirm it, and `tick` moves the playhead between them. `now` is in ms.
 * `rereads` tells whether the changed file of a track is being read again: a play that the engine
 * refuses meanwhile may only lack the file's new sample rate, so it goes on starting.
 */
export function createEngineTransport(
  audio: AudioPort,
  now: () => number,
  rereads: (trackId: string) => boolean = () => false,
): Transport & { tick(): void; dispose(): void } {
  let state: TransportState = {
    status: "stopped",
    trackId: null,
    positionSamples: 0,
    sampleRate: IDLE_SAMPLE_RATE,
    engine: engineOf(useEngineStatus.getState().status),
    driver: "app",
    heardAtMs: null,
  };
  let track: LoadedTrack | null = null;
  let seq = 0;
  let returnToStart = false;
  let startedFrom = 0;
  let beforeStart: "stopped" | "paused" = "stopped";
  // The seq of a local pause whose first answer carries the engine's exact position.
  let pauseSeq: number | null = null;
  // Where a play or a seek while playing began. The engine reports the sample being heard,
  // which trails it by the output latency, so the playhead waits here instead of stepping back.
  let holdAt: number | null = null;
  // The next tracks the engine was told to move on to since the last load, newest last. The
  // engine can move on to an earlier one before it hears of a later one.
  let promised: LoadedTrack[] = [];
  // The last promise sent, so one that has not changed is not sent again. Forgotten on a move by
  // the engine itself and on a load with no next track: the engine keeps the old next track's
  // music until a next command says there is none.
  let sent: { next: EngineTrack | null; endAction: EndOfTrack } | null = null;
  // The playhead passes `positionSamples` at `at`, and until then waits at `from` at least.
  let anchor = { positionSamples: 0, at: 0, from: 0 };
  // The engine's last word on when a position is heard. Every position shown, guessed or held,
  // is paired with the moment this line gives it, so the video reads one consistent clock.
  let heard: { positionSamples: number; atMs: number } | null = null;
  const listeners = new Set<(state: TransportState) => void>();

  const hear = (event: EngineTransportState) => {
    heard =
      event.status === "playing" && typeof event.heardAtMs === "number"
        ? { positionSamples: event.positionSamples, atMs: event.heardAtMs }
        : null;
  };

  const set = (patch: Partial<TransportState>) => {
    const next = { ...state, ...patch };
    next.heardAtMs =
      next.status === "playing" && heard
        ? heard.atMs + ((next.positionSamples - heard.positionSamples) * 1000) / next.sampleRate
        : null;
    next.refused = next.status === "starting" && !!next.refused;
    const same =
      next.refused === !!state.refused &&
      next.status === state.status &&
      next.trackId === state.trackId &&
      next.positionSamples === state.positionSamples &&
      next.sampleRate === state.sampleRate &&
      next.engine === state.engine &&
      next.driver === state.driver &&
      next.heardAtMs === state.heardAtMs;
    if (same) return;
    state = next;
    for (const listener of [...listeners]) listener(state);
  };
  const first = () => (track ? 0 - track.preRollSamples : 0);
  const last = () => track?.frames ?? 0;
  const nextSeq = () => {
    seq += 1;
    return seq;
  };
  const anchorAt = (positionSamples: number) => {
    anchor = { positionSamples, at: now(), from: positionSamples };
  };
  // Held at the end: the engine says when playback stops.
  const guess = () =>
    holdAt ??
    Math.min(
      Math.max(
        anchor.from,
        anchor.positionSamples + Math.round(((now() - anchor.at) * state.sampleRate) / 1000),
      ),
      last(),
    );

  const waitMs = ({ status, heardAtMs }: EngineTransportState) =>
    status === "playing" ? Math.max(0, (heardAtMs ?? 0) - Date.now()) : 0;
  /** Where the line of `event` is now: before its position while that is not heard yet. */
  const dueNow = (event: EngineTransportState) =>
    event.positionSamples - Math.round((waitMs(event) * state.sampleRate) / 1000);
  /**
   * Goes on by `event`; returns where the playhead is. What played before may sound until then,
   * so a playhead not yet at the new position neither jumps to it nor goes back.
   */
  const goOnBy = (event: EngineTransportState) => {
    const from =
      state.status === "playing"
        ? Math.min(Math.max(guess(), dueNow(event)), event.positionSamples)
        : event.positionSamples;
    anchor = { positionSamples: event.positionSamples, at: now() + waitMs(event), from };
    return from;
  };

  // A play the engine holds until the music is prepared is a play still starting.
  const shownStatus = (event: EngineTransportState): TransportState["status"] => {
    if (!event.playPending || event.status === "playing") return event.status;
    beforeStart = event.status;
    return "starting";
  };

  // The engine moved on to the promised next track by itself: same seq, the next track's id.
  const takeOver = (
    event: EngineTransportState,
    next: LoadedTrack,
    driver: TransportDriver = state.driver,
  ) => {
    track = next;
    promised = [];
    sent = null;
    holdAt = null;
    pauseSeq = null;
    startedFrom = event.positionSamples;
    anchorAt(event.positionSamples);
    anchor.at += waitMs(event);
    hear(event);
    set({
      status: shownStatus(event),
      trackId: next.id,
      positionSamples: event.positionSamples,
      sampleRate: next.sampleRate,
      driver,
    });
  };

  // The engine moves the playhead by the incoming timecode: what it says is the truth, and it
  // may not have applied the commands sent meanwhile, so its seq is not compared.
  const onChaseEvent = (event: EngineTransportState, driver: TransportDriver) => {
    if (event.trackId !== state.trackId) {
      // The driver is always applied, or the button stays on "Stop chasing" for good.
      const moved = promised.find((one) => one.id === event.trackId);
      if (moved) takeOver(event, moved, driver);
      else set({ driver });
      return;
    }
    const positionSamples = goOnBy(event);
    holdAt = null;
    pauseSeq = null;
    hear(event);
    set({ status: event.status, positionSamples, driver });
  };

  const waitsForRead = () => {
    if (!state.trackId || !rereads(state.trackId)) return false;
    set({ refused: true });
    return true;
  };

  const onEvent = (event: EngineTransportState) => {
    const driver = event.driver ?? "app";
    // Leaving a chase counts too: the commands sent during it were answered by stopping it.
    if (driver === "chase" || state.driver === "chase") {
      onChaseEvent(event, driver);
      return;
    }
    if (event.seq < seq) return;
    if (event.trackId !== state.trackId) {
      const moved =
        event.seq === seq ? promised.find((one) => one.id === event.trackId) : undefined;
      if (moved) takeOver(event, moved);
      return;
    }
    hear(event);
    const changed = event.status !== state.status;
    if (state.status === "starting" && !event.playPending && event.status !== "playing") {
      if (waitsForRead()) return;
    }
    const confirmsPause = pauseSeq !== null && event.seq === pauseSeq;
    if (confirmsPause) pauseSeq = null;
    if (event.status === "playing" && holdAt !== null) {
      if (event.positionSamples < holdAt) {
        set({ status: "playing", positionSamples: holdAt });
        return;
      }
      const positionSamples = goOnBy(event);
      holdAt = null;
      set({ status: "playing", positionSamples });
      return;
    }
    if (event.status !== "playing") holdAt = null;
    if (event.status === "playing") {
      // Corrections under 10 ms are left alone, so the playhead neither shakes nor steps back.
      const off = Math.abs(dueNow(event) - guess());
      if (changed || off > state.sampleRate / 100) {
        set({ status: "playing", positionSamples: goOnBy(event) });
      } else {
        set({});
      }
      return;
    }
    set({
      status: shownStatus(event),
      positionSamples: changed || confirmsPause ? event.positionSamples : state.positionSamples,
    });
  };

  const stopTransport = audio.onTransport(onEvent);
  const stopStatus = useEngineStatus.subscribe(({ status }, { status: before }) => {
    // The media problem comes before the engine's stopped answer to the play. One told already
    // may be the last track's, in a status sent before the engine took the new one.
    const failed =
      state.status === "starting" &&
      MEDIA_FIELDS.some(
        (field) =>
          status?.[field]?.code === "media" && !sameProblem(status[field], before?.[field]),
      );
    const ends = failed && !waitsForRead();
    set({ engine: engineOf(status), ...(ends ? { status: beforeStart } : {}) });
  });

  const tick = () => {
    if (state.status !== "playing") return;
    set({ positionSamples: guess() });
  };

  const moveTo = (positionSamples: number) => {
    const position = Math.min(Math.max(Math.round(positionSamples), first()), last());
    startedFrom = position;
    heard = null;
    holdAt = state.status === "playing" || state.status === "starting" ? position : null;
    anchorAt(position);
    set({ positionSamples: position });
    return position;
  };

  /** False when there is nothing to play, or it plays already. `asked`: it was starting before. */
  const startPlay = (asked = false) => {
    if (!track || track.frames === 0) return false;
    if (state.status === "playing" || state.status === "starting") return false;
    // The engine cannot play a long track until its cache on disk is made.
    if (!asked && useEngineStatus.getState().status?.preparing?.trackId === track.id) return false;
    startedFrom = state.positionSamples >= last() ? first() : state.positionSamples;
    holdAt = startedFrom;
    beforeStart = state.status;
    set({ status: "starting", refused: false, positionSamples: startedFrom });
    return true;
  };

  const stopChasing = () => {
    audio.stopChasing();
    saveFollow();
  };

  const transport: Transport & { tick(): void; dispose(): void } = {
    getState: () => state,
    subscribe(listener) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    load(next, promise, resume, again = false) {
      const retimed = !again && retimes(track, next);
      const edits = !again && track !== null && track.id === next?.id;
      const moves = state.status === "playing" || state.driver === "chase";
      const playsOn = !again && moves && newLength(track, next);
      track = next;
      heard = null;
      pauseSeq = null;
      holdAt = null;
      // The engine keeps its next track on a retime: the promise goes as any other.
      if (next && retimed) {
        audio.edit(nextSeq(), engineTrack(next));
        if (promise) transport.setNext(promise.next, promise.endAction);
        return;
      }
      // The engine forgets the next track on load too, but takes the one the load carries.
      const carried = next ? promise : undefined;
      promised = carried?.next && carried.endAction !== "stop" ? [carried.next] : [];
      const wanted = carried && {
        next: carried.next && engineTrack(carried.next),
        endAction: carried.endAction,
      };
      sent = wanted?.next ? wanted : null;
      if (next && playsOn) {
        // For an engine that stopped at the old end just now; past the new end, a play would start
        // the track over.
        const play = !!resume?.play && resume.positionSamples < next.frames;
        nextSeq();
        audio.edit(nextSeq(), engineTrack(next), wanted, resume && { ...resume, play });
        return;
      }
      set({
        status: "stopped",
        trackId: next?.id ?? null,
        positionSamples: first(),
        sampleRate: next?.sampleRate ?? IDLE_SAMPLE_RATE,
      });
      // A play there would start the track over.
      const pastEnd = !!resume && resume.positionSamples > last();
      if (!next || !edits) {
        audio.load(nextSeq(), next && engineTrack(next), wanted);
        if (resume) transport.seek(resume.positionSamples);
        if (resume?.play && !pastEnd && startPlay(true)) audio.play(nextSeq());
        return;
      }
      if (!resume) {
        audio.edit(nextSeq(), engineTrack(next), wanted);
        return;
      }
      const position = moveTo(resume.positionSamples);
      const play = resume.play && !pastEnd && startPlay(true);
      // The engine answers the load with the seq before, and only the last step with this one.
      nextSeq();
      audio.edit(nextSeq(), engineTrack(next), wanted, { positionSamples: position, play });
    },
    setNext(next, endAction) {
      // A stop promise keeps the others: the engine may have moved on before it arrived.
      if (next && endAction !== "stop") {
        promised = [...promised.filter((one) => one.id !== next.id), next].slice(
          -MAX_PROMISED_TRACKS,
        );
      }
      const wanted = next && engineTrack(next);
      if (sent && sent.endAction === endAction && sameTrack(sent.next, wanted)) return;
      sent = { next: wanted, endAction };
      audio.setNext(wanted, endAction);
    },
    play() {
      if (state.driver === "chase") {
        stopChasing();
        return;
      }
      if (startPlay()) audio.play(nextSeq());
    },
    pause() {
      if (state.driver === "chase") {
        stopChasing();
        return;
      }
      if (state.status === "starting") {
        holdAt = null;
        set({ status: beforeStart });
        pauseSeq = nextSeq();
        audio.pause(pauseSeq);
        return;
      }
      if (state.status !== "playing") return;
      tick();
      holdAt = null;
      set({
        status: "paused",
        positionSamples: returnToStart ? startedFrom : state.positionSamples,
      });
      pauseSeq = nextSeq();
      audio.pause(pauseSeq);
    },
    seek(positionSamples) {
      if (Number.isNaN(positionSamples)) return;
      if (state.driver === "chase") {
        stopChasing();
        return;
      }
      const position = moveTo(positionSamples);
      audio.seek(nextSeq(), position);
    },
    setReturnToStart(enabled) {
      returnToStart = enabled;
      audio.setReturnToStart(nextSeq(), enabled);
    },
    stopChasing,
    tick,
    dispose() {
      stopTransport();
      stopStatus();
    },
  };
  return transport;
}
