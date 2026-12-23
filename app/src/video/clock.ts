/** Drift under this is left to the video element. */
export const DRIFT_TOLERATED_SECONDS = 0.04;
/** Drift over this is corrected at once. */
export const DRIFT_SEEK_SECONDS = 0.08;
/** Drift between the two, this many calls in a row, is corrected too. */
export const DRIFT_STREAK = 5;
/** A held video sits this far inside its last frame, so the element does not go blank. */
const LAST_FRAME_MARGIN = 0.001;
/** A video held still may be this far from its frame before it is moved. */
const STILL_TOLERANCE_SECONDS = 0.02;

/** What the engine last said about the music, and when it was heard (ms since the Unix epoch). */
export interface VideoClockInput {
  status: "stopped" | "starting" | "playing" | "paused";
  positionSamples: number;
  sampleRate: number;
  /** When the engine says `positionSamples` reached the listener; null when it does not say. */
  heardAtMs: number | null;
  /** When the report came to the page, used when `heardAtMs` is null. */
  receivedAtMs: number;
}

export type VideoTarget =
  | { kind: "black" }
  | {
      kind: "frame";
      seconds: number;
      playing: boolean;
      /** Where the music comes in, while that is not heard yet: `seconds` is still before it. */
      comesInAt?: number;
    };

export interface VideoStep {
  seek?: number;
  play?: boolean;
  /** Drift calls in a row between tolerated and seeking; give it back on the next call. */
  streak: number;
}

/**
 * Where the video should be at `nowMs`. `videoSeconds` is the file's length when known, and
 * `trackSeconds` the length of the music.
 */
export function videoTarget(
  state: VideoClockInput,
  nowMs: number,
  offsetSeconds: number,
  videoSeconds: number | null,
  trackSeconds: number,
): VideoTarget {
  if (!(state.sampleRate > 0)) return { kind: "black" };
  const heard = state.positionSamples / state.sampleRate;
  const music = Math.min(
    state.status === "playing"
      ? heard + (nowMs - (state.heardAtMs ?? state.receivedAtMs)) / 1000
      : heard,
    trackSeconds,
  );
  if (!Number.isFinite(music)) return { kind: "black" };
  // Stopped at the very start, nothing has played yet; a video that starts before the music
  // shows the frame the music will start on.
  if (state.status === "stopped" && state.positionSamples === 0 && offsetSeconds >= 0) {
    return { kind: "black" };
  }
  if (music < offsetSeconds) return { kind: "black" };
  const seconds = music - offsetSeconds;
  if (videoSeconds !== null && seconds >= videoSeconds) {
    return { kind: "frame", seconds: videoSeconds - LAST_FRAME_MARGIN, playing: false };
  }
  const playing = state.status === "playing" && music < trackSeconds;
  return {
    kind: "frame",
    seconds,
    playing,
    ...(playing && music < heard
      ? { comesInAt: Math.min(heard, trackSeconds) - offsetSeconds }
      : {}),
  };
}

/** What to do to the video element so that it follows `target`; pure, the caller keeps `streak`. */
export function correction(
  target: VideoTarget,
  currentTime: number,
  paused: boolean,
  streak: number,
): VideoStep {
  if (target.kind === "black") return paused ? { streak: 0 } : { play: false, streak: 0 };
  const drift = Math.abs(currentTime - target.seconds);
  if (!target.playing) {
    return {
      ...(drift > STILL_TOLERANCE_SECONDS ? { seek: target.seconds } : {}),
      ...(paused ? {} : { play: false }),
      streak: 0,
    };
  }
  // Ahead of music that stands or has yet to begin, it waits for it: going back would show.
  const waits =
    currentTime > target.seconds &&
    currentTime <= (target.comesInAt ?? target.seconds) + DRIFT_SEEK_SECONDS;
  if (paused && waits) return { streak: 0 };
  const start = paused ? { play: true } : {};
  if (drift < DRIFT_TOLERATED_SECONDS) return { ...start, streak: 0 };
  if (drift <= DRIFT_SEEK_SECONDS && streak + 1 < DRIFT_STREAK) {
    return { ...start, streak: streak + 1 };
  }
  if (waits && target.comesInAt !== undefined) return { play: false, streak: 0 };
  return { seek: target.seconds, ...start, streak: 0 };
}
