import type { Cue, ProjectDocument } from "../backend/port";
import { formatFade } from "../document/cueText";
import { formatTimecode, timecodeFromFrameNumber, wrapFrame } from "../timecode/timecode";

/** Track, Time (offset added), Cue, Type, Label, Fade, Note. */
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
