export type {
  Cue,
  CueType,
  CueTypeVisibility,
  FrameRate,
  MediaRef,
  MediaSlot,
  ProjectDocument,
  Track,
  Trigger,
  TriggerKind,
  VideoSlot,
} from "../backend/port";

export const MAX_PRE_ROLL_SECONDS = 3600;
export const MAX_VIDEO_OFFSET_SECONDS = 3600;

/** Seconds of pre-roll from what was typed, or null when it is not a number in range. */
export function parsePreRoll(text: string): number | null {
  if (!/^\d+(\.\d+)?$/.test(text.trim())) return null;
  const seconds = Number(text);
  return seconds <= MAX_PRE_ROLL_SECONDS ? seconds : null;
}
