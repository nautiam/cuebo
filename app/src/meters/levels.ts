/** The bottom of the scale; anything lower reads as silence. */
export const METER_FLOOR_DB = -60;
export const METER_TOP_DB = 0;
export const METER_TICKS_DB = [-18, -6, 0] as const;
/** How long the peak mark stays where it was. */
export const HOLD_MS = 1500;
/** How fast the bar falls, and the mark once its hold is over. */
export const FALL_DB_PER_SECOND = 20;

/** One channel of a meter, in dBFS; minus infinity is silence. */
export interface ChannelMeter {
  /** The bar: up at once, down at the fall rate. */
  level: number;
  /** The peak mark as shown at `atMs`. */
  hold: number;
  /** The peak the mark holds, and when it was reached. */
  heldDb: number;
  heldAtMs: number;
  /** A peak reached 0 dBFS; kept until cleared. */
  clipped: boolean;
  atMs: number;
}

export function toDb(peak: number): number {
  if (!(peak > 0)) return Number.NEGATIVE_INFINITY;
  return 20 * Math.log10(peak);
}

/** Where `db` sits on the scale, from 0 at the floor to 1 at the top. */
export function meterFraction(db: number): number {
  if (!(db > METER_FLOOR_DB)) return 0;
  return Math.min(1, (db - METER_FLOOR_DB) / (METER_TOP_DB - METER_FLOOR_DB));
}

const floored = (db: number) => (db > METER_FLOOR_DB ? db : Number.NEGATIVE_INFINITY);

function heldAt(meter: ChannelMeter, nowMs: number): number {
  const over = nowMs - meter.heldAtMs - HOLD_MS;
  return over > 0 ? meter.heldDb - (FALL_DB_PER_SECOND * over) / 1000 : meter.heldDb;
}

const SILENT: ChannelMeter = {
  level: Number.NEGATIVE_INFINITY,
  hold: Number.NEGATIVE_INFINITY,
  heldDb: Number.NEGATIVE_INFINITY,
  heldAtMs: 0,
  clipped: false,
  atMs: 0,
};

/**
 * The meters at `nowMs`, after `peaks` (linear, one per channel; 0 when nothing new came). The
 * number of channels follows `peaks`: a new channel starts silent, a gone one is dropped.
 */
export function step(
  state: readonly ChannelMeter[],
  peaks: readonly number[],
  nowMs: number,
): ChannelMeter[] {
  return peaks.map((peak, channel) => {
    const before = state[channel] ?? { ...SILENT, atMs: nowMs };
    const db = toDb(peak);
    const seconds = Math.max(0, nowMs - before.atMs) / 1000;
    const level = floored(Math.max(db, before.level - FALL_DB_PER_SECOND * seconds));
    const shown = heldAt(before, nowMs);
    const louder = db >= shown;
    return {
      level,
      hold: floored(louder ? db : shown),
      heldDb: louder ? db : before.heldDb,
      heldAtMs: louder ? nowMs : before.heldAtMs,
      clipped: before.clipped || peak >= 1,
      atMs: nowMs,
    };
  });
}

/** Clears the clip light of `channel`, or of every channel. */
export function resetClip(state: readonly ChannelMeter[], channel?: number): ChannelMeter[] {
  return state.map((meter, at) =>
    channel === undefined || channel === at ? { ...meter, clipped: false } : meter,
  );
}
