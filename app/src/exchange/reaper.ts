import type { Cue, FrameRate, ProjectDocument } from "../backend/port";
import { resolveFollowers } from "../document/followers";
import { exactFps } from "../timecode/timecode";

export const REAPER_HEADER = ["#", "Name", "Start", "End", "Length"] as const;

/** Time from the start of the music as m:ss.mmm; minutes go past 59. */
function reaperTime(frame: number, rate: FrameRate): string {
  const [frames, seconds] = exactFps(rate);
  const total = Math.round((Math.abs(frame) * 1000 * seconds) / frames);
  const minutes = Math.floor(total / 60_000);
  const secs = String(Math.floor((total % 60_000) / 1000)).padStart(2, "0");
  const millis = String(total % 1000).padStart(3, "0");
  return `${frame < 0 ? "-" : ""}${minutes}:${secs}.${millis}`;
}

function markerName(cue: Cue): string {
  const name = [cue.number ?? "", cue.label].filter((part) => part.trim() !== "").join(" ");
  // A line break inside a quoted cell is not something a marker list should have to read.
  return name.replace(/\r\n|[\r\n]/g, " ");
}

/**
 * The header, then one marker per cue in time order. Times count from the first sample of each
 * cue's track, without its timecode offset or pre-roll: the music sits at the start of the
 * REAPER project.
 */
export function reaperRows(doc: ProjectDocument, cues: readonly Cue[]): string[][] {
  const placed = new Map(resolveFollowers(doc, doc).cues.map((cue) => [cue.id, cue]));
  const tracks = new Map(doc.tracks.map((track, index) => [track.id, { track, index }]));
  const typeOrder = new Map(doc.cueTypes.map((type, index) => [type.id, index]));
  const timed = cues.flatMap((given) => {
    const cue = placed.get(given.id) ?? given;
    const at = tracks.get(cue.trackId);
    if (!at) return [];
    const [frames, seconds] = exactFps(at.track.frameRate);
    return [{ cue, rate: at.track.frameRate, seconds: (cue.frame * seconds) / frames, at }];
  });
  timed.sort(
    (a, b) =>
      a.seconds - b.seconds ||
      a.at.index - b.at.index ||
      (typeOrder.get(a.cue.typeId) ?? 0) - (typeOrder.get(b.cue.typeId) ?? 0),
  );
  return [
    [...REAPER_HEADER],
    ...timed.map(({ cue, rate }, index) => [
      `M${index + 1}`,
      markerName(cue),
      reaperTime(cue.frame, rate),
      "",
      "",
    ]),
  ];
}
