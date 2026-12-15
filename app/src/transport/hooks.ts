import { useEffect, useMemo, useSyncExternalStore } from "react";
import { useDocument } from "../document/store";
import { useTrackMedia } from "../project/mediaCache";
import { useServices } from "../services";
import { useSettings } from "../settings/store";
import type { LoadedTrack, TransportState } from "./port";

// What a track without readable audio is timed in.
export const FALLBACK_SAMPLE_RATE = 48000;

export function useTransportState(): TransportState {
  const { transport } = useServices();
  return useSyncExternalStore(transport.subscribe, transport.getState);
}

/** The selected track as the transport needs it; a track without audio has no length. */
export function useSelectedTrackTiming(): LoadedTrack | null {
  const track = useDocument((state) =>
    state.document.tracks.find((candidate) => candidate.id === state.selectedTrackId),
  );
  const media = useTrackMedia(track?.id ?? null);
  const id = track?.id ?? null;
  const sampleRate = media.status === "ready" ? media.analysis.sampleRate : FALLBACK_SAMPLE_RATE;
  const frames = media.status === "ready" ? media.analysis.frames : 0;
  const preRollSamples = Math.round((track?.preRollSeconds ?? 0) * sampleRate);
  return useMemo(
    () => (id ? { id, sampleRate, frames, preRollSamples } : null),
    [id, sampleRate, frames, preRollSamples],
  );
}

/** Keeps the transport on the selected track and on the saved return-to-start choice. */
export function useTransportSync(): void {
  const { transport } = useServices();
  const timing = useSelectedTrackTiming();
  const returnToStart = useSettings((state) => state.settings.returnToStartOnStop);
  useEffect(() => transport.load(timing), [transport, timing]);
  useEffect(() => transport.setReturnToStart(returnToStart), [transport, returnToStart]);
  useEffect(() => () => transport.load(null), [transport]);
}
