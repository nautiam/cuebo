import type { FrameRate, TimecodeInStatus } from "../backend/port";
import { frameNumberFromTimecode, parseTimecode, sampleAtFrame } from "./timecode";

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
  return (
    sampleAtFrame(frame.value, sampleRate, rate) -
    sampleAtFrame(track.offsetFrames, sampleRate, track.frameRate)
  );
}
