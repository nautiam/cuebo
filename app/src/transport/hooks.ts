import { useEffect, useMemo, useRef, useSyncExternalStore } from "react";
import type { EndOfTrack, Track } from "../backend/port";
import { endOfTrackFor, nextTrackOf } from "../document/nextTrack";
import { useDocument } from "../document/store";
import { useTrackMedia } from "../project/mediaCache";
import { useServices } from "../services";
import { useSettings } from "../settings/store";
import { nearestFrameSample } from "../timecode/timecode";
import { type LoadedTrack, MAX_PROMISED_TRACKS, type Transport, type TransportState } from "./port";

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
  return useTrackTiming(track);
}

/** The track after the selected one, when its audio has been read; it is analysed ahead too. */
export function useNextTrackTiming(): LoadedTrack | null {
  const next = useDocument((state) => nextTrackOf(state.document, state.selectedTrackId));
  const { timing } = useTrackTiming(next ?? undefined);
  // A next track with nothing to play is no next track.
  return timing && timing.mediaPath !== null && timing.frames > 0 ? timing : null;
}

export function useTrackTiming(track: Track | undefined) {
  const media = useTrackMedia(track?.id ?? null);
  const id = track?.id ?? null;
  const ready = media.status === "ready";
  const sampleRate = ready ? media.analysis.sampleRate : FALLBACK_SAMPLE_RATE;
  const frames = ready ? media.analysis.frames : 0;
  const preRollSamples = Math.round((track?.preRollSeconds ?? 0) * sampleRate);
  const mediaPath = ready ? (track?.media.main?.absolutePath ?? null) : null;
  const frameRate = track?.frameRate ?? "30";
  const offsetFrames = track?.offsetFrames ?? 0;
  // A string, so the same channels make the same timing and the engine is not told twice.
  const ltcKey = (track?.ltcChannels ?? []).join(",");
  const timing = useMemo<LoadedTrack | null>(
    () =>
      id
        ? {
            id,
            sampleRate,
            frames,
            preRollSamples,
            mediaPath,
            frameRate,
            offsetFrames,
            ltcChannels: ltcKey === "" ? [] : ltcKey.split(",").map(Number),
          }
        : null,
    [id, sampleRate, frames, preRollSamples, mediaPath, frameRate, offsetFrames, ltcKey],
  );
  return { timing, settled: media.status !== "loading" };
}

interface NextPromise {
  next: LoadedTrack | null;
  endAction: EndOfTrack;
}

function promiseNext(transport: Transport, promised: { current: string[] }, promise: NextPromise) {
  const { next, endAction } = promise;
  if (next && endAction !== "stop") {
    promised.current = [...promised.current.filter((id) => id !== next.id), next.id].slice(
      -MAX_PROMISED_TRACKS,
    );
  }
  transport.setNext(next, endAction);
}

/** Keeps the transport on the selected track and on the saved return-to-start choice. */
export function useTransportSync(): void {
  const { transport } = useServices();
  const { timing, settled } = useSelectedTrack();
  const returnToStart = useSettings((state) => state.settings.returnToStartOnStop);
  // Held until the new track's audio is read, since its length and rate come with it.
  const carried = useRef<{ trackId: string; seconds: number } | null>(null);
  const loaded = useRef<LoadedTrack | null>(null);
  // The tracks promised to the transport since its last load, newest last.
  const promised = useRef<string[]>([]);
  const lastPromise = useRef<NextPromise | null>(null);
  const next = useNextTrackTiming();
  const selected = useDocument((state) =>
    state.document.tracks.find((track) => track.id === state.selectedTrackId),
  );
  const settings = useSettings((state) => state.settings);
  const endAction = selected ? endOfTrackFor(selected, settings) : "stop";

  // When the transport moves on to the promised track by itself, the list follows it.
  useEffect(
    () =>
      transport.subscribe((state) => {
        const moved = state.trackId !== null && promised.current.includes(state.trackId);
        if (!moved) return;
        promised.current = [];
        const { document, selectedTrackId, selectTrack } = useDocument.getState();
        if (!document.tracks.some((track) => track.id === state.trackId)) {
          // Deleted as the engine reached it: its cues are gone, so stop at the end of the one before.
          const before = loaded.current;
          transport.load(before);
          if (before) transport.seek(before.frames);
          // A promise of a deleted track waits for the effect below, which sends the new next.
          const promise = lastPromise.current;
          const gone = promise?.next && !document.tracks.some((t) => t.id === promise.next?.id);
          if (promise && !gone) promiseNext(transport, promised, promise);
          return;
        }
        if (selectedTrackId !== state.trackId) selectTrack(state.trackId);
      }),
    [transport],
  );

  useEffect(() => {
    const before = transport.getState();
    const previous = loaded.current;
    loaded.current = timing;
    // The transport moved on to this track itself: it has it loaded and playing already.
    if (timing && before.trackId === timing.id && previous?.id !== timing.id) return;
    // The engine needs the new frame rate or offset, but the playhead stays where it was.
    if (
      timing &&
      previous?.id === timing.id &&
      before.trackId === timing.id &&
      previous.sampleRate === timing.sampleRate &&
      previous.frames === timing.frames &&
      previous.preRollSamples === timing.preRollSamples
    ) {
      promised.current = [];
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
    promised.current = [];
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
  // After the load above, since a load forgets the next track; `timing` is a dependency for that.
  // biome-ignore lint/correctness/useExhaustiveDependencies: each load needs the promise again
  useEffect(() => {
    lastPromise.current = { next, endAction };
    promiseNext(transport, promised, lastPromise.current);
  }, [transport, timing, next, endAction]);
  useEffect(() => transport.setReturnToStart(returnToStart), [transport, returnToStart]);
  useEffect(() => () => transport.load(null), [transport]);
}
