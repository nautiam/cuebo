import type { FrameRate, TimecodeInStatus } from "../backend/port";
import {
  exactFps,
  frameNumberFromTimecode,
  framesPerDay,
  parseTimecode,
  sampleAtFrame,
  wrapFrame,
} from "./timecode";

/**
 * Where the incoming timecode is in a track, in samples from the first sample of its music
 * (negative in the pre-roll). Null while the source is not locked, when the timecode belongs to
 * another track, or when it cannot be read.
 */
export function incomingSample(
  incoming: TimecodeInStatus,
  track: { frameRate: FrameRate; offsetFrames: number },
  sampleRate: number,
): number | null {
  if (incoming.state !== "locked" && incoming.state !== "freewheel") return null;
  if (incoming.problem === "otherTrack" || incoming.timecode === null) return null;
  const rate = incoming.rate ?? track.frameRate;
  const parsed = parseTimecode(incoming.timecode, rate);
  if (!parsed.ok) return null;
  const frame = frameNumberFromTimecode(parsed.value, rate);
  if (!frame.ok) return null;
  // Placed by time: the offset is a number of frames of the track, the timecode of the sender's.
  // Within half a day either way, so midnight is crossed the short way, as the core does.
  const [num, den] = exactFps(rate);
  const [trackNum, trackDen] = exactFps(track.frameRate);
  const origin = (track.offsetFrames * num * trackDen) / (den * trackNum);
  const day = framesPerDay(rate);
  let into = wrapFrame(frame.value - origin, rate);
  if (into >= day / 2) into -= day;
  return sampleAtFrame(into, sampleRate, rate);
}
