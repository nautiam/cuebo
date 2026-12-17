import { useEffect, useMemo, useRef } from "react";
import type { EngineTrack } from "../backend/port";
import { useDocument } from "../document/store";
import { useTracksMedia } from "../project/mediaCache";
import { useServices } from "../services";

/**
 * Tells the engine every track of the show with its length and timing, so that it can say which
 * track incoming timecode belongs to. A track whose audio is not read yet is left out until it is.
 */
export function useEngineTracks(): void {
  const { backend } = useServices();
  const audio = backend.audio;
  const tracks = useDocument((state) => state.document.tracks);
  const media = useTracksMedia(tracks);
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
          },
        ];
      }),
    [tracks, media],
  );
  // Compared by content: undo and unrelated edits make new objects with the same values.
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
