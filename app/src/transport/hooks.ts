import { useEffect, useMemo, useRef, useSyncExternalStore } from "react";
import { useDocument } from "../document/store";
import { useTrackMedia } from "../project/mediaCache";
import { useServices } from "../services";
import { useSettings } from "../settings/store";
import { nearestFrameSample } from "../timecode/timecode";
import type { LoadedTrack, TransportState } from "./port";

// What a track without readable audio is timed in.
export const FALLBACK_SAMPLE_RATE = 48000;

export function useTransportState(): TransportState {
  const { transport } = useServices();
  return useSyncExternalStore(transport.subscribe, transport.getState);
}

/** The selected track as the transport needs it; a track without audio has no length. */
export function useSelectedTrackTiming(): LoadedTrack | null {
  return useSelectedTrack().timing;
}

function useSelectedTrack() {
  const track = useDocument((state) =>
    state.document.tracks.find((candidate) => candidate.id === state.selectedTrackId),
  );
  const media = useTrackMedia(track?.id ?? null);
  const id = track?.id ?? null;
  const ready = media.status === "ready";
  const sampleRate = ready ? media.analysis.sampleRate : FALLBACK_SAMPLE_RATE;
  const frames = ready ? media.analysis.frames : 0;
  const preRollSamples = Math.round((track?.preRollSeconds ?? 0) * sampleRate);
  const mediaPath = ready ? (track?.media.main?.absolutePath ?? null) : null;
  const frameRate = track?.frameRate ?? "30";
  const offsetFrames = track?.offsetFrames ?? 0;
  const timing = useMemo<LoadedTrack | null>(
    () =>
      id ? { id, sampleRate, frames, preRollSamples, mediaPath, frameRate, offsetFrames } : null,
    [id, sampleRate, frames, preRollSamples, mediaPath, frameRate, offsetFrames],
  );
  return { timing, settled: media.status !== "loading" };
}

/** Keeps the transport on the selected track and on the saved return-to-start choice. */
export function useTransportSync(): void {
  const { transport } = useServices();
  const { timing, settled } = useSelectedTrack();
  const returnToStart = useSettings((state) => state.settings.returnToStartOnStop);
  // Held until the new track's audio is read, since its length and rate come with it.
  const carried = useRef<{ trackId: string; seconds: number } | null>(null);
  const loaded = useRef<LoadedTrack | null>(null);
  useEffect(() => {
    const before = transport.getState();
    const previous = loaded.current;
    loaded.current = timing;
    // The engine needs the new frame rate or offset, but the playhead stays where it was.
    if (
      timing &&
      previous?.id === timing.id &&
      before.trackId === timing.id &&
      previous.sampleRate === timing.sampleRate &&
      previous.frames === timing.frames &&
      previous.preRollSamples === timing.preRollSamples
    ) {
      transport.load(timing);
      transport.seek(before.positionSamples);
      if (before.status === "playing" || before.status === "starting") transport.play();
      return;
    }
    if (timing && before.trackId && before.trackId !== timing.id) {
      carried.current = useSettings.getState().settings.tracks.skipToStartOnChange
        ? null
        : { trackId: timing.id, seconds: before.positionSamples / before.sampleRate };
    } else if (carried.current?.trackId !== timing?.id) {
      carried.current = null;
    }
    transport.load(timing);
    const keep = carried.current;
    const frameRate = useDocument
      .getState()
      .document.tracks.find((track) => track.id === timing?.id)?.frameRate;
    if (!keep || !timing || !frameRate) return;
    const sample = Math.round(keep.seconds * timing.sampleRate);
    transport.seek(nearestFrameSample(sample, timing.sampleRate, frameRate));
    if (settled) carried.current = null;
  }, [transport, timing, settled]);
  useEffect(() => transport.setReturnToStart(returnToStart), [transport, returnToStart]);
  useEffect(() => () => transport.load(null), [transport]);
}
