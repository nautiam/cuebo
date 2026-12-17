import type { OscEvent, ProjectDocument } from "../backend/port";
import { hiddenTypeIds } from "../document/cueQueries";
import { exactFps, formatTimecode, timecodeFromFrameNumber, wrapFrame } from "../timecode/timecode";
import { expandPlaceholders, type PlaceholderCue } from "./placeholders";
import { parseCell } from "./syntax";

/**
 * The messages a track sends, in time order. A cue sends its own message, or its type's when it
 * has none; names in braces are replaced; a message that is empty or does not read is left out.
 * A cue of a type hidden on the track is left out as it is from the list and from an export.
 */
export function oscEvents(
  doc: ProjectDocument,
  trackId: string,
  sampleAtFrame: (frame: number) => number,
): OscEvent[] {
  const track = doc.tracks.find((candidate) => candidate.id === trackId);
  if (!track) return [];
  const types = new Map(doc.cueTypes.map((type) => [type.id, type]));
  const hidden = new Set(hiddenTypeIds(doc, trackId));
  const [num, den] = exactFps(track.frameRate);
  const events: OscEvent[] = [];
  for (const cue of doc.cues) {
    const type = types.get(cue.typeId);
    if (cue.trackId !== trackId || !type || hidden.has(type.id)) continue;
    const template = cue.osc !== "" ? cue.osc : type.osc;
    if (template.trim() === "") continue;
    const shown = timecodeFromFrameNumber(
      wrapFrame(cue.frame + track.offsetFrames, track.frameRate),
      track.frameRate,
    );
    const values: PlaceholderCue = {
      number: cue.number,
      type: type.name,
      label: cue.label,
      command: cue.command,
      note: cue.note,
      seconds: (cue.frame * den) / num,
      hhmmssff: formatTimecode(shown),
      fade: cue.fadeUp,
      outFade: cue.fadeDown,
    };
    const text = expandPlaceholders(template, values);
    if (!("ok" in parseCell(text))) continue;
    events.push({ sample: sampleAtFrame(cue.frame), dest: 0, text });
  }
  // A stable sort: cues on one sample keep the order of the list.
  return events.sort((a, b) => a.sample - b.sample);
}
