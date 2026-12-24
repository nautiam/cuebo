import { useEffect, useMemo, useRef, useSyncExternalStore } from "react";
import type { EngineAux, Track, VideoSlot } from "../backend/port";
import { endOfTrackFor, nextTrackOf } from "../document/nextTrack";
import { useDocument } from "../document/store";
import { useMediaLoads, useTrackMedia } from "../project/mediaCache";
import { useSession } from "../project/session";
import { useServices } from "../services";
import { useSettings } from "../settings/store";
import { nearestFrameSample } from "../timecode/timecode";
import { playablePath } from "../video/sources";
import {
  type LoadedTrack,
  MAX_PROMISED_TRACKS,
  type NextPromise,
  type Transport,
  type TransportState,
} from "./port";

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
  // Promising it again with a new mix loads nothing, and the engine starts it at the right level.
  const mix = JSON.stringify([next?.media.main?.gainDb, next?.media.aux1, next?.media.aux2]);
  // biome-ignore lint/correctness/useExhaustiveDependencies: `mix` is what `next` says of it
  const mixed = useMemo(
    () =>
      timing && {
        ...timing,
        mainGainDb: next?.media.main?.gainDb ?? 0,
        aux: [
          engineAux(next ?? undefined, "aux1", timing.aux[0]?.path ?? null),
          engineAux(next ?? undefined, "aux2", timing.aux[1]?.path ?? null),
        ] as LoadedTrack["aux"],
      },
    [timing, mix],
  );
  // A next track with nothing to play is no next track.
  return mixed && mixed.mediaPath !== null && mixed.frames > 0 ? mixed : null;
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
  const unverified = useSession((state) => state.unverifiedPaths);
  const aux1 = playablePath(track, "aux1", unverified);
  const aux2 = playablePath(track, "aux2", unverified);
  // A track loaded again is sent with the mix it has now.
  const loads = useMediaLoads();
  // The mix is read here but is no dependency: a new timing reloads the track, and a mix change
  // must not move the playhead. `useSlotMix` sends it instead.
  // biome-ignore lint/correctness/useExhaustiveDependencies: see above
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
            mainGainDb: track?.media.main?.gainDb ?? 0,
            aux: [engineAux(track, "aux1", aux1), engineAux(track, "aux2", aux2)],
          }
        : null,
    [
      id,
      sampleRate,
      frames,
      preRollSamples,
      mediaPath,
      frameRate,
      offsetFrames,
      ltcKey,
      aux1,
      aux2,
      loads,
    ],
  );
  return { timing, settled: media.status !== "loading" };
}

export function engineAux(
  track: Track | undefined,
  slot: VideoSlot,
  path: string | null,
): EngineAux | null {
  const ref = track?.media[slot];
  if (!ref || !path) return null;
  return { path, offsetSeconds: ref.offsetSeconds, gainDb: ref.gainDb, muted: ref.muted };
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
  // `end`: where the playhead stands instead, since the track, as last read, is too short for it.
  const carried = useRef<{ trackId: string; seconds: number; end?: number } | null>(null);
  const loaded = useRef<LoadedTrack | null>(null);
  // The tracks promised to the transport since its last load, newest last.
  const promised = useRef<string[]>([]);
  const lastPromise = useRef<NextPromise | null>(null);
  const next = useNextTrackTiming();
  const selected = useDocument((state) =>
    state.document.tracks.find((track) => track.id === state.selectedTrackId),
  );
  const loads = useMediaLoads();
  const loadsDone = useRef(loads);
  const settings = useSettings((state) => state.settings);
  const endAction = selected ? endOfTrackFor(selected, settings) : "stop";
  // Read by the load below without being its dependency: a new promise must not load again.
  const upcoming = useRef<NextPromise>({ next, endAction });
  upcoming.current = { next, endAction };

  // When the transport moves on to the promised track by itself, the list follows it.
  useEffect(
    () =>
      transport.subscribe((state) => {
        const end = carried.current?.end;
        if (end !== undefined && end !== state.positionSamples) carried.current = null;
        const moved = state.trackId !== null && promised.current.includes(state.trackId);
        if (!moved) return;
        promised.current = [];
        const { document, selectedTrackId, selectTrack } = useDocument.getState();
        if (!document.tracks.some((track) => track.id === state.trackId)) {
          // Deleted as the engine reached it: its cues are gone, so stop at the end of the one before.
          const before = loaded.current;
          // A promise of a deleted track waits for the effect below, which sends the new next.
          const promise = lastPromise.current;
          const gone = promise?.next && !document.tracks.some((t) => t.id === promise.next?.id);
          const standing = promise && !gone ? promise : undefined;
          transport.load(before, standing);
          if (before) transport.seek(before.frames);
          if (standing) promiseNext(transport, promised, standing);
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
    const again = loadsDone.current !== loads;
    loadsDone.current = loads;
    // The transport moved on to this track itself: it has it loaded and playing already.
    if (timing && before.trackId === timing.id && previous?.id !== timing.id) return;
    const wanted = carried.current?.end === undefined ? null : carried.current.seconds;
    const placeAt = (seconds: number, { sampleRate, frameRate }: LoadedTrack) =>
      nearestFrameSample(Math.round(seconds * sampleRate), sampleRate, frameRate);
    // The engine needs the new frame rate or offset, but the playhead stays where it was; so it
    // does when the file changed and has another length.
    if (
      timing &&
      previous?.id === timing.id &&
      before.trackId === timing.id &&
      previous.sampleRate === timing.sampleRate &&
      (previous.frames === timing.frames ||
        (timing.mediaPath !== null && previous.mediaPath === timing.mediaPath)) &&
      previous.preRollSamples === timing.preRollSamples
    ) {
      promised.current = [];
      const play = before.status === "playing" || before.status === "starting";
      // A chase puts it at the timecode itself.
      const positionSamples = wanted === null ? before.positionSamples : placeAt(wanted, timing);
      const resume = before.driver === "chase" ? undefined : { positionSamples, play };
      transport.load(timing, upcoming.current, resume, again);
      return;
    }
    if (
      before.driver !== "chase" &&
      timing?.mediaPath &&
      previous?.id === timing.id &&
      before.trackId === timing.id &&
      previous.mediaPath === timing.mediaPath &&
      previous.sampleRate !== timing.sampleRate
    ) {
      // Its file changed: the playhead keeps its time.
      promised.current = [];
      const resume = {
        positionSamples: placeAt(wanted ?? before.positionSamples / before.sampleRate, timing),
        play: before.status === "playing" || before.status === "starting",
      };
      transport.load(timing, upcoming.current, resume, again);
      return;
    }
    if (before.driver === "chase") {
      // The timecode places the new track; a seek would end the chase.
      carried.current = null;
    } else if (timing && before.trackId && before.trackId !== timing.id) {
      carried.current = useSettings.getState().settings.tracks.skipToStartOnChange
        ? null
        : { trackId: timing.id, seconds: before.positionSamples / before.sampleRate };
    } else if (carried.current?.trackId !== timing?.id) {
      carried.current = null;
    }
    promised.current = [];
    transport.load(timing, upcoming.current, undefined, again);
    const keep = carried.current;
    if (!keep || !timing) return;
    const sample = placeAt(keep.seconds, timing);
    transport.seek(sample);
    if (!settled) return;
    const short = timing.mediaPath !== null && sample > timing.frames;
    carried.current = short ? { ...keep, end: timing.frames } : null;
  }, [transport, timing, settled, loads]);
  // After the load above: what it carried is not sent again, a load without it is.
  // biome-ignore lint/correctness/useExhaustiveDependencies: each load needs the promise again
  useEffect(() => {
    lastPromise.current = { next, endAction };
    promiseNext(transport, promised, lastPromise.current);
  }, [transport, timing, next, endAction]);
  useEffect(() => transport.setReturnToStart(returnToStart), [transport, returnToStart]);
  useEffect(() => () => transport.load(null), [transport]);
}
