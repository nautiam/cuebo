import { useEffect, useMemo, useRef, useSyncExternalStore } from "react";
import { create } from "zustand";
import type { EngineTrack, MediaSlot, SlotMix, Track } from "../backend/port";
import { useDocument } from "../document/store";
import { useTracksMedia } from "../project/mediaCache";
import { useSession } from "../project/session";
import { useServices } from "../services";
import { playablePath } from "../video/sources";
import { engineAux } from "./hooks";

/**
 * Tells the engine every track of the show with its length and timing, so that it can say which
 * track incoming timecode belongs to. A track whose audio is not read yet is left out until it is.
 */
export function useEngineTracks(): void {
  const { backend } = useServices();
  const audio = backend.audio;
  const tracks = useDocument((state) => state.document.tracks);
  const media = useTracksMedia(tracks);
  const unverified = useSession((state) => state.unverifiedPaths);
  const list = useMemo(
    () =>
      tracks.flatMap((track, index): EngineTrack[] => {
        const state = media[index];
        const path = track.media.main?.absolutePath;
        if (!path || state?.status !== "ready") return [];
        const { sampleRate, frames } = state.analysis;
        return [
          {
            id: track.id,
            mediaPath: path,
            sampleRate,
            frames,
            preRollSamples: Math.round(track.preRollSeconds * sampleRate),
            frameRate: track.frameRate,
            offsetFrames: track.offsetFrames,
            ltcChannels: [...track.ltcChannels],
            mainGainDb: track.media.main?.gainDb ?? 0,
            aux: [
              engineAux(track, "aux1", playablePath(track, "aux1", unverified)),
              engineAux(track, "aux2", playablePath(track, "aux2", unverified)),
            ],
          },
        ];
      }),
    [tracks, media, unverified],
  );
  // Compared by content: undo and unrelated edits make new objects with the same values. The
  // mix is in it so a track the engine moves to by itself starts at the right level.
  const key = JSON.stringify(list);
  const sent = useRef("[]");
  // biome-ignore lint/correctness/useExhaustiveDependencies: `key` is what `list` says
  useEffect(() => {
    if (!audio || sent.current === key) return;
    sent.current = key;
    try {
      audio.setTracks(list);
    } catch (error) {
      console.error("engine_set_tracks", error);
    }
  }, [audio, key]);
}

/** A slot's volume while its slider is held, heard before the document takes it. */
export interface MixPreview {
  trackId: string;
  slot: MediaSlot;
  gainDb: number;
}

export const useMixPreview = create<{ preview: MixPreview | null }>(() => ({ preview: null }));

const NO_SLOT_MIX: SlotMix = { offsetSeconds: 0, gainDb: 0, muted: false };

export function slotMixOf(
  track: Track | undefined,
  preview: MixPreview | null,
): [SlotMix, SlotMix, SlotMix] {
  const gain = (slot: MediaSlot) =>
    preview && preview.trackId === track?.id && preview.slot === slot
      ? preview.gainDb
      : (track?.media[slot]?.gainDb ?? 0);
  const aux = (slot: "aux1" | "aux2"): SlotMix => {
    const ref = track?.media[slot];
    return ref
      ? { offsetSeconds: ref.offsetSeconds, gainDb: gain(slot), muted: ref.muted }
      : NO_SLOT_MIX;
  };
  return [{ offsetSeconds: 0, gainDb: gain("main"), muted: false }, aux("aux1"), aux("aux2")];
}

/** Sends the loaded track's mix whenever it changes, and again for every track the engine loads. */
export function useSlotMix(): void {
  const { backend, transport } = useServices();
  const audio = backend.audio;
  const trackId = useSyncExternalStore(transport.subscribe, () => transport.getState().trackId);
  const track = useDocument((state) =>
    trackId ? state.document.tracks.find((candidate) => candidate.id === trackId) : undefined,
  );
  const preview = useMixPreview((state) => state.preview);
  const mix = useMemo(() => slotMixOf(track, preview), [track, preview]);
  const key = JSON.stringify([trackId, mix]);
  const sent = useRef("");
  // biome-ignore lint/correctness/useExhaustiveDependencies: `key` is what `mix` says
  useEffect(() => {
    if (sent.current === key) return;
    sent.current = key;
    if (!audio || !trackId) return;
    audio.setSlotMix(trackId, mix).catch((error) => console.error("engine_set_slot_mix", error));
  }, [audio, key]);
}
