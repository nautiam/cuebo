import type { Track } from "../document/model";
import { useDocument } from "../document/store";
import { trackLength } from "../project/mediaCache";
import { frameAtSample } from "../timecode/timecode";
import { FALLBACK_SAMPLE_RATE } from "../transport/hooks";
import type { Transport } from "../transport/port";

export interface TrackBounds {
  track: Track;
  sampleRate: number;
  /** The frame of the last sample; null while the length is not known. */
  maxFrame: number | null;
}

export function selectedTrackBounds(): TrackBounds | null {
  const { document, selectedTrackId } = useDocument.getState();
  const track = document.tracks.find((candidate) => candidate.id === selectedTrackId);
  if (!track) return null;
  const length = trackLength(track.id);
  if (!length) return { track, sampleRate: FALLBACK_SAMPLE_RATE, maxFrame: null };
  const last = Math.max(0, length.frames - 1);
  return {
    track,
    sampleRate: length.sampleRate,
    maxFrame: frameAtSample(last, length.sampleRate, track.frameRate),
  };
}

export function playheadFrame(transport: Transport, bounds: TrackBounds): number {
  const sample = Math.max(0, transport.getState().positionSamples);
  const frame = frameAtSample(sample, bounds.sampleRate, bounds.track.frameRate);
  return bounds.maxFrame === null ? frame : Math.min(frame, bounds.maxFrame);
}
