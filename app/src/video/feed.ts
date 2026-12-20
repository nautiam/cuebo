import { useEffect, useRef, useSyncExternalStore } from "react";
import { create } from "zustand";
import type { Backend, Cue, CueType, Track, VideoSettings, VideoSlot } from "../backend/port";
import { trackCues } from "../document/cueQueries";
import { useDocument } from "../document/store";
import { trackLength } from "../project/mediaCache";
import { useSession } from "../project/session";
import { useSettings } from "../settings/store";
import type { Transport } from "../transport/port";
import { useVideoSource, type VideoSource } from "./sources";
import { shownSlot } from "./VideoView";
import type { FeedCue, VideoFeed, VideoWindowControl } from "./windowBridge";

/** Whether the video window is open, as the shell last said. */
export const useVideoWindow = create<{ open: boolean }>(() => ({ open: false }));

const errorText = (reason: unknown): string =>
  typeof reason === "object" && reason !== null && "message" in reason
    ? String(reason.message)
    : String(reason);

let toggling: Promise<void> | null = null;

/** Opens the video window, or closes it when it is open. A failure is shown, never thrown. */
export function toggleVideoWindow(control: VideoWindowControl | null): Promise<void> {
  if (!control) return Promise.resolve();
  // `open` changes only when the shell says so: a second press before then would build the
  // window twice.
  toggling ??= (useVideoWindow.getState().open ? control.close() : control.open())
    .catch((reason) => {
      console.error("video window", reason);
      useSession.setState({
        notice: { kind: "info", key: "video.windowFailed", values: { message: errorText(reason) } },
      });
    })
    .finally(() => {
      toggling = null;
    });
  return toggling;
}

/** What the shell takes in a feed; more is refused whole, so the page cuts it down first. */
export const FEED_LIMITS = { cues: 20_000, cueTypes: 256, textBytes: 4096 } as const;

const encoder = new TextEncoder();

function cut(text: string): string {
  // A UTF-8 character is at most 4 bytes: most texts need no count at all.
  if (text.length * 4 <= FEED_LIMITS.textBytes) return text;
  if (encoder.encode(text).length <= FEED_LIMITS.textBytes) return text;
  let out = "";
  let bytes = 0;
  for (const char of text) {
    bytes += encoder.encode(char).length;
    if (bytes > FEED_LIMITS.textBytes) break;
    out += char;
  }
  return out;
}

/** The feed within the shell's limits, and whether anything had to go. */
export function fitFeed(feed: VideoFeed): { feed: VideoFeed; trimmed: boolean } {
  const manyCues = feed.cues.length > FEED_LIMITS.cues;
  const manyTypes = feed.cueTypes.length > FEED_LIMITS.cueTypes;
  let trimmed = manyCues || manyTypes;
  // Sent on every change, so a cue is made again only when one of its texts is cut.
  let cues = manyCues ? feed.cues.slice(0, FEED_LIMITS.cues) : feed.cues;
  for (let i = 0; i < cues.length; i += 1) {
    const cue = cues[i] as FeedCue;
    const label = cut(cue.label);
    const note = cut(cue.note);
    if (label === cue.label && note === cue.note) continue;
    if (cues === feed.cues) cues = [...cues];
    cues[i] = { ...cue, label, note };
    trimmed = true;
  }
  let video = feed.video;
  if (video) {
    const name = cut(video.name);
    if (name !== video.name) {
      video = { ...video, name };
      trimmed = true;
    }
  }
  if (!trimmed) return { feed, trimmed };
  const cueTypes = manyTypes ? feed.cueTypes.slice(0, FEED_LIMITS.cueTypes) : feed.cueTypes;
  return { feed: { ...feed, video, cues, cueTypes }, trimmed };
}

export interface FeedInput {
  track: Track | undefined;
  slot: VideoSlot | null;
  cues: readonly Cue[];
  cueTypes: readonly CueType[];
  source: VideoSource | null;
  name: string;
  missing: boolean;
  trackSeconds: number | null;
  video: VideoSettings;
  language: string;
}

/** Only what the overlays need: a cue's OSC text, a file's path and the rest stay here. */
export function buildFeed(input: FeedInput): VideoFeed {
  const { track, slot, source } = input;
  const media = slot ? track?.media[slot] : null;
  const refused = source?.status === "refused";
  const url = source?.status === "ready" ? source.url : null;
  // Nothing to say until the shell has answered, unless the file is not there at all.
  const known = input.missing || refused || url !== null;
  return {
    trackId: track?.id ?? null,
    video:
      media && known
        ? {
            url: input.missing || refused ? "" : (url ?? ""),
            name: input.name,
            offsetSeconds: media.offsetSeconds,
            missing: input.missing,
            refused: refused && !input.missing,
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
 * Keeps the video window told what the loaded track shows, while it is open: the track the
 * transport has, or the selected one, with the address the main window already plays it from.
 */
export function useVideoWindowFeed(
  control: VideoWindowControl | null,
  backend: Backend,
  transport: Transport,
  language: string,
): void {
  const loaded = useSyncExternalStore(transport.subscribe, () => transport.getState().trackId);
  const selected = useDocument((state) => state.selectedTrackId);
  const track = useDocument((state) =>
    state.document.tracks.find((one) => one.id === (loaded ?? selected)),
  );
  const slot = shownSlot(track);
  const source = useVideoSource(track?.id ?? null, slot);
  const shown = useRef({ track, slot, source });
  shown.current = { track, slot, source };
  const kick = useRef<(() => void) | null>(null);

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
    let stopped = false;
    // Told once each: until a send works again, and per track.
    let failing = false;
    let trimmedFor: string | null = null;

    const send = () => {
      timer = null;
      if (stopped || !useVideoWindow.getState().open) return;
      const { track, slot, source } = shown.current;
      const { document } = useDocument.getState();
      const path = slot ? (track?.media[slot]?.absolutePath ?? null) : null;
      const length = track ? trackLength(track.id) : null;
      const { feed, trimmed } = fitFeed(
        buildFeed({
          track,
          slot,
          cues: track ? trackCues(document, track.id, null) : [],
          cueTypes: document.cueTypes,
          source,
          name: path ? backend.fileName(path) : "",
          missing: path !== null && useSession.getState().unverifiedPaths.includes(path),
          trackSeconds: length ? length.frames / length.sampleRate : null,
          video: useSettings.getState().settings.video,
          language,
        }),
      );
      const text = JSON.stringify(feed);
      if (text === sent) return;
      sent = text;
      if (trimmed && trimmedFor !== feed.trackId) {
        trimmedFor = feed.trackId;
        const values = { count: FEED_LIMITS.cues };
        useSession.setState({ notice: { kind: "info", key: "video.feedTrimmed", values } });
      }
      control.sendFeed(feed).then(
        () => {
          failing = false;
        },
        (reason) => {
          // Sent again by the next schedule: the notice below, then each recheck.
          if (sent === text) sent = "";
          if (failing) return;
          failing = true;
          console.error("video feed", reason);
          const values = { message: errorText(reason) };
          useSession.setState({ notice: { kind: "info", key: "video.feedFailed", values } });
        },
      );
    };
    const schedule = () => {
      timer ??= setTimeout(send, SEND_AFTER_MS);
    };
    kick.current = schedule;
    const stops = [
      useVideoWindow.subscribe((state, before) => {
        // A window that opens again starts from nothing.
        if (state.open && !before.open) sent = "";
        schedule();
      }),
      useDocument.subscribe(schedule),
      useSession.subscribe(schedule),
      useSettings.subscribe(schedule),
    ];
    const recheck = setInterval(schedule, RECHECK_MS);
    schedule();
    return () => {
      stopped = true;
      kick.current = null;
      for (const stop of stops) stop();
      clearInterval(recheck);
      if (timer) clearTimeout(timer);
    };
  }, [control, backend, language]);

  // biome-ignore lint/correctness/useExhaustiveDependencies: a new track, slot or address is sent
  useEffect(() => kick.current?.(), [track, slot, source]);
}
