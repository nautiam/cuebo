import { useEffect, useRef } from "react";
import { useDocument } from "../document/store";
import { useServices } from "../services";
import { sampleAtFrame } from "../timecode/timecode";
import { useNextTrackTiming, useSelectedTrackTiming } from "../transport/hooks";
import type { LoadedTrack } from "../transport/port";
import { oscEvents } from "./events";

/**
 * Tells the engine what each track it holds sends: the loaded track and the one promised after
 * it. It is told again when the messages change, and when a track is loaded afresh, since the
 * engine takes a load as the start of that track. Nothing is sent when nothing changed.
 */
export function useOscSync(): void {
  const { backend } = useServices();
  const audio = backend.audio;
  const tracks = useDocument((state) => state.document.tracks);
  const cues = useDocument((state) => state.document.cues);
  const cueTypes = useDocument((state) => state.document.cueTypes);
  const visibility = useDocument((state) => state.document.cueTypeVisibility);
  const selected = useSelectedTrackTiming();
  const next = useNextTrackTiming();
  // What the engine was last told for each track: the load it was told under, and the messages.
  const told = useRef(new Map<string, { timing: LoadedTrack; json: string }>());

  // biome-ignore lint/correctness/useExhaustiveDependencies: tracks, cues, types and visibility are what the messages are made of
  useEffect(() => {
    if (!audio) return;
    const document = useDocument.getState().document;
    const playable = new Set<string>();
    for (const timing of [selected, next]) {
      if (!timing || timing.mediaPath === null || timing.frames === 0) continue;
      playable.add(timing.id);
      const events = oscEvents(document, timing.id, (frame) =>
        sampleAtFrame(frame, timing.sampleRate, timing.frameRate),
      );
      const json = JSON.stringify(events);
      const before = told.current.get(timing.id);
      if (before && before.timing === timing && before.json === json) continue;
      told.current.set(timing.id, { timing, json });
      audio
        .setOscEvents(timing.id, events)
        .catch((reason) => console.error("osc_set_events", reason));
    }
    // A track the engine no longer holds is told again when it comes back.
    for (const id of told.current.keys()) if (!playable.has(id)) told.current.delete(id);
  }, [audio, selected, next, tracks, cues, cueTypes, visibility]);
}
