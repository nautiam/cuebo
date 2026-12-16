import type { Cue, FrameRate, ProjectDocument } from "../backend/port";
import { resolveFollowers } from "../document/followers";
import { exactFps, nominalFps, timecodeFromFrameNumber, wrapFrame } from "../timecode/timecode";

export const CHAMSYS_HEADER = ["Timecode", "Name", "Comment", "Options"] as const;

const NAME_BYTES = 15;
const COMMENT_BYTES = 159;

const pad2 = (n: number) => String(n).padStart(2, "0");
const encoder = new TextEncoder();
const segmenter = new Intl.Segmenter(undefined, { granularity: "grapheme" });

/**
 * `hh:mm:ss.cc` for the timecode of `frame` (offset already added). MagicQ reads the digits after
 * the dot as whole hundredths of a second, so the frames of the label are turned into those.
 */
export function magicqTime(frame: number, rate: FrameRate): string {
  const tc = timecodeFromFrameNumber(wrapFrame(frame, rate), rate);
  const hundredths = Math.floor((tc.frames * 100) / nominalFps(rate));
  return `${pad2(tc.hours)}:${pad2(tc.minutes)}:${pad2(tc.seconds)}.${pad2(hundredths)}`;
}

/** At most `maxBytes` of UTF-8, cut between displayed characters, after NFC. */
export function cutUtf8(text: string, maxBytes: number): string {
  let used = 0;
  let out = "";
  for (const { segment } of segmenter.segment(text.normalize("NFC"))) {
    used += encoder.encode(segment).length;
    if (used > maxBytes) break;
    out += segment;
  }
  return out;
}

// MagicQ keeps a quote as two apostrophes, and a line break would split the row.
function clean(text: string): string {
  return text
    .normalize("NFC")
    .replaceAll('"', "'")
    .replace(/\r\n|[\r\n]/g, " ");
}

/**
 * The header, then one row per cue: the time MagicQ will receive (the track's offset added), the
 * cue number and label as a name of at most 15 bytes, and the whole name and the note as a comment.
 */
export function chamsysRows(doc: ProjectDocument, cues: readonly Cue[]): string[][] {
  const placed = new Map(resolveFollowers(doc, doc).cues.map((cue) => [cue.id, cue]));
  const tracks = new Map(doc.tracks.map((track, index) => [track.id, { track, index }]));
  const typeOrder = new Map(doc.cueTypes.map((type, index) => [type.id, index]));
  const timed = cues.flatMap((given) => {
    const cue = placed.get(given.id) ?? given;
    const at = tracks.get(cue.trackId);
    if (!at) return [];
    const rate = at.track.frameRate;
    const position = wrapFrame(cue.frame + at.track.offsetFrames, rate);
    const [frames, seconds] = exactFps(rate);
    return [{ cue, rate, position, seconds: (position * seconds) / frames, track: at.index }];
  });
  timed.sort(
    (a, b) =>
      a.seconds - b.seconds ||
      a.track - b.track ||
      (typeOrder.get(a.cue.typeId) ?? 0) - (typeOrder.get(b.cue.typeId) ?? 0),
  );
  return [
    [...CHAMSYS_HEADER],
    ...timed.map(({ cue, rate, position }) => {
      const full = clean([cue.number ?? "", cue.label].filter((p) => p.trim() !== "").join(" "));
      const comment = [full, clean(cue.note)].filter((part) => part.trim() !== "").join(" / ");
      return [
        magicqTime(position, rate),
        cutUtf8(full, NAME_BYTES),
        cutUtf8(comment, COMMENT_BYTES),
        "",
      ];
    }),
  ];
}
