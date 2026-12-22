import type { Cue, FrameRate, ProjectDocument } from "../backend/port";
import { nominalFps, timecodeFromFrameNumber, wrapFrame } from "../timecode/timecode";
import { duplicateNumbers, trackConsoleCues } from "./consoleCueNumbers";

const pad2 = (n: number) => String(n).padStart(2, "0");

/** Seconds as onPC writes them: `5.000`, `1m05.500`, `1h02m05.500`. */
export function ma3Time(seconds: number, decimals = 3): string {
  const unit = 10 ** decimals;
  const scaled = Math.round(seconds * unit);
  const whole = Math.floor(scaled / unit);
  const rest = `${whole % 60}.${String(scaled % unit).padStart(decimals, "0")}`;
  if (whole < 60) return rest;
  const minutes = Math.floor(whole / 60) % 60;
  if (whole < 3600) return `${minutes}m${rest.padStart(decimals + 3, "0")}`;
  // shortcut: hours form unseen in samples, check on onPC
  return `${Math.floor(whole / 3600)}h${pad2(minutes)}m${rest.padStart(decimals + 3, "0")}`;
}

/** The label of `frame` in whole frames of the nominal rate: what the console counts in. */
export function labelFrames(frame: number, rate: FrameRate): number {
  const tc = timecodeFromFrameNumber(wrapFrame(frame, rate), rate);
  return ((tc.hours * 60 + tc.minutes) * 60 + tc.seconds) * nominalFps(rate) + tc.frames;
}

export const attr = (text: string) =>
  text
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;")
    // biome-ignore lint/suspicious/noControlCharactersInRegex: XML 1.0 cannot hold them.
    .replace(/[\u0000-\u001f\u007f]/g, " ");

/**
 * The timecode XML for the track at `index` (sequence and timecode `index + 1`): one Goto per cue
 * of `cues` on it, to the cue's console number, at the time the console receives minus the offset.
 */
export function grandma3Xml(
  doc: ProjectDocument,
  index: number,
  cues: readonly Cue[],
): { text: string; warnings: string[] } {
  const track = doc.tracks[index];
  if (!track) return { text: "", warnings: [] };
  const rate = track.frameRate;
  const fps = nominalFps(rate);
  const exported = new Set(cues.map((cue) => cue.id));
  const { cues: all, numbers } = trackConsoleCues(doc, track);
  const start = labelFrames(track.offsetFrames, rate);
  const day = 86_400 * fps;
  // Labels start again at 00:00:00:00 after midnight, so a later label can read lower than the offset.
  const timed = all
    .filter(({ cue }) => exported.has(cue.id))
    .map(({ cue, position }) => ({ cue, at: (labelFrames(position, rate) - start + day) % day }))
    .sort((a, b) => a.at - b.at);
  const sequence = index + 1;
  const last = timed.at(-1)?.at ?? 0;
  // shortcut: no track length in the document, so the timecode ends 10 s after its last event
  const duration = Math.ceil(last / fps) + 10;
  const events = timed.flatMap(({ cue, at }) => {
    const number = numbers.get(cue.id) ?? "";
    return [
      `                        <CmdEvent Name="Goto" Time="${ma3Time(at / fps)}" CueDestination="Cue ${number}">`,
      `                            <RealtimeCmd Type="Key" ExecToken="Goto" ValCueDestination="0.6.${sequence - 1}.${Math.round(Number(number) * 1000)}"/>`,
      "                        </CmdEvent>",
    ];
  });
  const text = [
    '\uFEFF<?xml version="1.0" encoding="UTF-8"?>',
    '<GMA3 DataVersion="2.5.1.1">',
    `    <Timecode Duration="${ma3Time(duration, 2)}" OffsetTCSlot="${ma3Time(start / fps, 2)}" LoopCount="0" TCSlot="0" AutoStop="No" SwitchOff="Keep Playbacks" TimeDisplayFormat="10d11h23m45" FrameReadout="${fps} fps">`,
    '        <TrackGroup Play="" Rec="">',
    // Without a marker track onPC drops the track's target and every event, and says nothing.
    '            <MarkerTrack Name="Marker"/>',
    `            <Track Name="${attr(track.name)}" Target="ShowData.DataPools.Default.Sequences.${sequence}" Play="" Rec="">`,
    '                <TimeRange Duration="To End" Play="" Rec="">',
    "                    <CmdSubTrack>",
    ...events,
    "                    </CmdSubTrack>",
    "                </TimeRange>",
    "            </Track>",
    "        </TrackGroup>",
    "    </Timecode>",
    "</GMA3>",
    "",
  ].join("\n");
  return {
    text,
    warnings: duplicateNumbers(
      track.name,
      timed.map(({ cue }) => numbers.get(cue.id) ?? ""),
    ),
  };
}
