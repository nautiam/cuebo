import type { EndOfTrack, ProjectDocument, Settings, Track } from "../backend/port";

export const END_OF_TRACK: readonly EndOfTrack[] = ["stop", "playNext", "advance"];

/** The track after `trackId` in the project's list; the last track has none. */
export function nextTrackOf(document: ProjectDocument, trackId: string | null): Track | null {
  const index = document.tracks.findIndex((track) => track.id === trackId);
  if (index < 0) return null;
  return document.tracks[index + 1] ?? null;
}

/** What `track` does at its end: its own choice, or the settings'. */
export function endOfTrackFor(track: Track, settings: Settings): EndOfTrack {
  // `??` also covers files and settings written before the field existed.
  return track.endOfTrack ?? settings.tracks.endOfTrack ?? "stop";
}
