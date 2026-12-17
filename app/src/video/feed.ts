import { useEffect } from "react";
import { create } from "zustand";
import type { Backend, Cue, CueType, Track, VideoSettings, VideoSlot } from "../backend/port";
import { trackCues } from "../document/cueQueries";
import { useDocument } from "../document/store";
import { trackLength } from "../project/mediaCache";
import { useSession } from "../project/session";
import { useSettings } from "../settings/store";
import type { Transport } from "../transport/port";
import type { VideoFeed, VideoWindowControl } from "./windowBridge";

/** Whether the video window is open, as the shell last said. */
export const useVideoWindow = create<{ open: boolean }>(() => ({ open: false }));

/** Opens the video window, or closes it when it is open. */
export function toggleVideoWindow(control: VideoWindowControl | null): Promise<void> {
  if (!control) return Promise.resolve();
  return useVideoWindow.getState().open ? control.close() : control.open();
}

/** The slot shown for a track: Video 1, or Video 2 when Video 1 is hidden or empty. */
export function windowSlot(track: Track | undefined): VideoSlot | null {
  for (const slot of ["aux1", "aux2"] as const) {
    const media = track?.media[slot];
    if (media && !media.hidden) return slot;
  }
  return null;
}

export interface FeedInput {
  track: Track | undefined;
  cues: readonly Cue[];
  cueTypes: readonly CueType[];
  url: string | null;
  name: string;
  missing: boolean;
  trackSeconds: number | null;
  video: VideoSettings;
  language: string;
}

/** Only what the overlays need: a cue's OSC text, a file's path and the rest stay here. */
export function buildFeed(input: FeedInput): VideoFeed {
  const { track } = input;
  const slot = windowSlot(track);
  const media = slot ? track?.media[slot] : null;
  return {
    trackId: track?.id ?? null,
    video:
      media && input.url !== null
        ? {
            url: input.url,
            name: input.name,
            offsetSeconds: media.offsetSeconds,
            missing: input.missing,
          }
        : null,
    trackSeconds: input.trackSeconds ?? 0,
    frameRate: track?.frameRate ?? "25",
    offsetFrames: track?.offsetFrames ?? 0,
    cues: input.cues.map(({ id, frame, typeId, label, number, note }) => ({
      id,
      frame,
      typeId,
      label,
      number,
      note,
    })),
    cueTypes: input.cueTypes.map(({ id, color }) => ({ id, color })),
    notesOverlay: input.video.notesOverlay,
    windowOverlay: input.video.windowOverlay,
    language: input.language,
  };
}

const SEND_AFTER_MS = 100;
// The music's length is read in the background; a late one is picked up by this.
const RECHECK_MS = 1000;

/**
 * Keeps the video window told what the loaded track shows, while it is open. The track is the
 * one the transport has, or the selected one.
 */
export function useVideoWindowFeed(
  control: VideoWindowControl | null,
  backend: Backend,
  transport: Transport,
  language: string,
): void {
  useEffect(() => {
    if (!control) return;
    const stop = control.onWindow((open) => useVideoWindow.setState({ open }));
    return () => {
      stop();
      useVideoWindow.setState({ open: false });
    };
  }, [control]);

  useEffect(() => {
    if (!control) return;
    let sent = "";
    let timer: ReturnType<typeof setTimeout> | null = null;
    let served: { key: string; url: Promise<string | null> } | null = null;
    let stopped = false;
    let trackId = transport.getState().trackId;

    const urlOf = (track: Track, slot: VideoSlot): Promise<string | null> => {
      const path = track.media[slot]?.absolutePath ?? "";
      const key = `${track.id}\n${slot}\n${path}`;
      if (served?.key !== key) {
        served = { key, url: backend.serveVideo(track.id, slot, path).catch(() => null) };
      }
      return served.url;
    };

    const send = async () => {
      timer = null;
      if (!useVideoWindow.getState().open) return;
      const { document, selectedTrackId } = useDocument.getState();
      const shown = transport.getState().trackId ?? selectedTrackId;
      const track = document.tracks.find((one) => one.id === shown);
      const slot = windowSlot(track);
      const path = slot ? (track?.media[slot]?.absolutePath ?? null) : null;
      const missing = path !== null && useSession.getState().unverifiedPaths.includes(path);
      const url = track && slot && path && !missing ? await urlOf(track, slot) : null;
      const length = track ? trackLength(track.id) : null;
      const feed = buildFeed({
        track,
        cues: track ? trackCues(document, track.id, null) : [],
        cueTypes: document.cueTypes,
        url: url ?? (missing ? "" : null),
        name: path ? backend.fileName(path) : "",
        missing,
        trackSeconds: length ? length.frames / length.sampleRate : null,
        video: useSettings.getState().settings.video,
        language,
      });
      const text = JSON.stringify(feed);
      if (stopped || text === sent) return;
      sent = text;
      await control.sendFeed(feed).catch((reason) => console.error("video feed", reason));
    };
    const schedule = () => {
      timer ??= setTimeout(() => void send(), SEND_AFTER_MS);
    };
    const stops = [
      useVideoWindow.subscribe((state, before) => {
        // A window that opens again starts from nothing.
        if (state.open && !before.open) sent = "";
        schedule();
      }),
      useDocument.subscribe(schedule),
      useSession.subscribe(schedule),
      useSettings.subscribe(schedule),
      transport.subscribe((state) => {
        if (state.trackId === trackId) return;
        trackId = state.trackId;
        schedule();
      }),
    ];
    const recheck = setInterval(schedule, RECHECK_MS);
    schedule();
    return () => {
      stopped = true;
      for (const stop of stops) stop();
      clearInterval(recheck);
      if (timer) clearTimeout(timer);
    };
  }, [control, backend, transport, language]);
}
