import type { EngineLevels, Settings } from "../backend/port";

const levelsOf = (settings: Settings): EngineLevels => ({
  volumeDb: settings.audioOutput.volumeDb,
  ltcLevelDb: settings.timecode.ltc.levelDb,
  ltcMuted: settings.timecode.ltc.muted,
});

/** What the shell's `apply` sends the engine on a save: the file's levels, when they changed. */
export function shellLevels(before: Settings, after: Settings): EngineLevels | null {
  const was = levelsOf(before);
  const now = levelsOf(after);
  const same =
    was.volumeDb === now.volumeDb &&
    was.ltcLevelDb === now.ltcLevelDb &&
    was.ltcMuted === now.ltcMuted;
  return same ? null : now;
}
