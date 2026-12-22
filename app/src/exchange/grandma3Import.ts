import type { FrameRate } from "../backend/port";
import { formatTimecode, nominalFps } from "../timecode/timecode";
import type { ImportMapping } from "./importMap";

export interface Ma3Event {
  /** From the timecode's start, before its offset. */
  seconds: number;
  number: string;
  label: string;
}

export interface Ma3Skipped {
  otherToken: number;
  noDestination: number;
  unreadable: number;
}

export interface Ma3Track {
  /** Empty when the track has no name. */
  name: string;
  /** Its place among every track in the file, from 1. */
  position: number;
  offset: number;
  events: Ma3Event[];
  /** Go+ events taken in: they fire the cue without asserting it. */
  goPlus: number;
  skipped: Ma3Skipped;
}

export interface Ma3File {
  /** The tracks with at least one cue to import. */
  tracks: Ma3Track[];
  oldVersion: boolean;
}

export const MA3_MAPPING_COLUMNS: ImportMapping["columns"] = { time: 0, number: 1, label: 2 };

const TIME = /^(?:(\d+)d)?(?:(\d+)h)?(?:(\d+)m)?(\d+(?:\.\d+)?)$/;
// Pool 6 is the sequences; the last part is the cue number times 1000.
const SEQUENCE_CUE = /^0\.6\.\d+\.(\d+)$/;
const NUMBERED = /^Cue \d+(?:\.\d+)?$/;

function seconds(text: string | null): number | null {
  const match = TIME.exec(text?.trim() ?? "");
  if (!match) return null;
  const [, days = "0", hours = "0", minutes = "0", rest = "0"] = match;
  return ((Number(days) * 24 + Number(hours)) * 60 + Number(minutes)) * 60 + Number(rest);
}

const children = (parent: Element, name: string) =>
  Array.from(parent.children).filter((child) => child.nodeName === name);

function isOld(version: string | null): boolean {
  const match = /^(\d+)\./.exec(version ?? "");
  return !match || Number(match[1]) < 2;
}

function readTrack(element: Element, position: number, offset: number | null): Ma3Track {
  const track: Ma3Track = {
    name: element.getAttribute("Name") ?? "",
    position,
    offset: offset ?? 0,
    events: [],
    goPlus: 0,
    skipped: { otherToken: 0, noDestination: 0, unreadable: 0 },
  };
  for (const timeRange of children(element, "TimeRange")) {
    const start = timeRange.hasAttribute("Start") ? seconds(timeRange.getAttribute("Start")) : 0;
    for (const sub of children(timeRange, "CmdSubTrack")) {
      for (const event of children(sub, "CmdEvent")) {
        const command = children(event, "RealtimeCmd")[0];
        const token = command?.getAttribute("ExecToken") ?? event.getAttribute("Name");
        if (token !== "Goto" && token !== "Go+") {
          track.skipped.otherToken += 1;
          continue;
        }
        const cue = SEQUENCE_CUE.exec(command?.getAttribute("ValCueDestination")?.trim() ?? "");
        if (!cue) {
          track.skipped.noDestination += 1;
          continue;
        }
        const time = seconds(event.getAttribute("Time"));
        if (offset === null || start === null || time === null) {
          track.skipped.unreadable += 1;
          continue;
        }
        if (token === "Go+") track.goPlus += 1;
        // A cue without a name shows as "Cue 3.5" here; one with a name shows its name.
        const destination = event.getAttribute("CueDestination") ?? "";
        track.events.push({
          seconds: start + time,
          number: String(Number(cue[1]) / 1000),
          label: NUMBERED.test(destination) ? "" : destination,
        });
      }
    }
  }
  return track;
}

export function readGrandma3(text: string): Ma3File | null {
  const doc = new DOMParser().parseFromString(text.replace(/^\uFEFF/, ""), "application/xml");
  const root = doc.documentElement;
  if (doc.getElementsByTagName("parsererror").length > 0 || root.nodeName !== "GMA3") return null;
  const timecodes = children(root, "Timecode");
  if (timecodes.length === 0) return null;
  const tracks: Ma3Track[] = [];
  let position = 0;
  for (const timecode of timecodes) {
    const offset = seconds(timecode.getAttribute("OffsetTCSlot") ?? "0");
    for (const group of children(timecode, "TrackGroup")) {
      for (const element of children(group, "Track")) {
        position += 1;
        // onPC drops the target of a track whose sequence it cannot find and keeps its events.
        const target = element.getAttribute("Target");
        if (target !== null && !target.includes(".Sequences.")) continue;
        const track = readTrack(element, position, offset);
        if (track.events.length > 0) tracks.push(track);
      }
    }
  }
  return { tracks, oldVersion: isOld(root.getAttribute("DataVersion")) };
}

export function ma3Rows(track: Ma3Track, rate: FrameRate): string[][] {
  const fps = nominalFps(rate);
  const day = 86_400 * fps;
  // Rounded apart, as the writer wrote each from whole frames.
  const start = Math.round(track.offset * fps);
  return track.events.map((event) => {
    const label = (start + Math.round(event.seconds * fps)) % day;
    const tc = {
      hours: Math.floor(label / (fps * 3600)),
      minutes: Math.floor(label / (fps * 60)) % 60,
      seconds: Math.floor(label / fps) % 60,
      frames: label % fps,
    };
    // Drop frame skips labels 00 and 01 of most minutes: the next label is where the cue fires.
    if (rate === "29.97" && tc.seconds === 0 && tc.frames < 2 && tc.minutes % 10 !== 0) {
      tc.frames = 2;
    }
    return [formatTimecode(tc), event.number, event.label];
  });
}
