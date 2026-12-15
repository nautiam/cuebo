import type { FrameRate } from "../backend/port";

/** As shown next to the clock: drop-frame is marked, the rest carry the unit. */
export function rateLabel(rate: FrameRate): string {
  return rate === "29.97" ? "29.97 DF" : `${rate} FPS`;
}

export function rateOptionLabel(rate: FrameRate): string {
  return rate === "29.97" ? "29.97 DF" : rate;
}

export function formatDuration(seconds: number): string {
  const sign = seconds < 0 ? "-" : "";
  const whole = Math.floor(Math.abs(seconds));
  const h = Math.floor(whole / 3600);
  const m = Math.floor((whole % 3600) / 60);
  const s = String(whole % 60).padStart(2, "0");
  return h > 0 ? `${sign}${h}:${String(m).padStart(2, "0")}:${s}` : `${sign}${m}:${s}`;
}
