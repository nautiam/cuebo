import type { Cue, ProjectDocument, Track } from "../backend/port";
import { formatFade } from "../document/cueText";
import { formatTimecode, timecodeFromFrameNumber, wrapFrame } from "../timecode/timecode";

/** Track, Time (offset added), Cue, Type, Label, Fade, Note: what is copied as text too. */
export function cueRow(doc: ProjectDocument, cue: Cue): string[] {
  const track = doc.tracks.find((candidate) => candidate.id === cue.trackId);
  const type = doc.cueTypes.find((candidate) => candidate.id === cue.typeId);
  const time = track
    ? formatTimecode(
        timecodeFromFrameNumber(
          wrapFrame(cue.frame + track.offsetFrames, track.frameRate),
          track.frameRate,
        ),
      )
    : "";
  return [
    track?.name ?? "",
    time,
    cue.number ?? "",
    type?.name ?? "",
    cue.label,
    formatFade(cue),
    cue.note,
  ];
}

/** The chosen tracks in project order, each with its cues of the chosen types by time. */
export function cuesByTrack(
  doc: ProjectDocument,
  trackIds: readonly string[],
  typeIds: readonly string[],
): { track: Track; cues: Cue[] }[] {
  const tracks = new Set(trackIds);
  const types = new Set(typeIds);
  const typeOrder = new Map(doc.cueTypes.map((type, index) => [type.id, index]));
  return doc.tracks
    .filter((track) => tracks.has(track.id))
    .map((track) => ({
      track,
      cues: doc.cues
        .filter((cue) => cue.trackId === track.id && types.has(cue.typeId))
        .sort(
          (a, b) =>
            a.frame - b.frame || (typeOrder.get(a.typeId) ?? 0) - (typeOrder.get(b.typeId) ?? 0),
        ),
    }));
}
