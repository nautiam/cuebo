import { type ReactNode, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { isVideoFile, type Track, type VideoSlot } from "../backend/port";
import { trackCues } from "../document/cueQueries";
import { useDocument } from "../document/store";
import { useTrackMedia } from "../project/mediaCache";
import { useSession } from "../project/session";
import { useServices } from "../services";
import { useSettings } from "../settings/store";
import { useTransportState } from "../transport/hooks";
import type { TransportState } from "../transport/port";
import { correction, type VideoClockInput, videoTarget } from "./clock";
import { NotesOverlay } from "./NotesOverlay";
import { useVideoSource } from "./sources";
import "./video.css";

/** The slot the video area shows: the first of Media 2 and 3 that holds a video and is not hidden. */
export function shownSlot(track: Track | undefined): VideoSlot | null {
  for (const slot of ["aux1", "aux2"] as const) {
    const media = track?.media[slot];
    if (media && !media.hidden && isVideoFile(media.absolutePath)) return slot;
  }
  return null;
}

/**
 * What the clock needs from a transport state, for the video of `trackId`. The engine's moment
 * of hearing when the state has one; otherwise the moment of reading, `nowMs`.
 */
export function transportClock(
  state: TransportState,
  trackId: string,
  nowMs: number,
): VideoClockInput {
  const ours = state.trackId === trackId;
  return {
    // Another track loaded: this video waits at its start, black.
    status: ours ? state.status : "stopped",
    positionSamples: ours ? state.positionSamples : 0,
    sampleRate: state.sampleRate,
    heardAtMs: ours ? (state.heardAtMs ?? null) : null,
    receivedAtMs: nowMs,
  };
}

/** What `stepVideo` keeps from one step to the next. */
export interface StepMemo {
  /** Drift calls in a row between tolerated and seeking. */
  streak: number;
  /** When the element was last told to seek. */
  seekAtMs: number | null;
}

export const FIRST_STEP: StepMemo = { streak: 0, seekAtMs: null };

/** Seeks are this far apart at least, so a slow decoder is not asked again and again. */
export const SEEK_INTERVAL_MS = 100;

const HAVE_CURRENT_DATA = 2;

/**
 * Moves the element one step towards where the music is. `idle` when the element was already
 * where it should be and nothing was done.
 */
export function stepVideo(
  element: HTMLVideoElement,
  input: VideoClockInput,
  nowMs: number,
  offsetSeconds: number,
  trackSeconds: number,
  memo: StepMemo,
): { memo: StepMemo; black: boolean; idle: boolean } {
  const duration = Number.isFinite(element.duration) ? element.duration : null;
  const target = videoTarget(input, nowMs, offsetSeconds, duration, trackSeconds);
  // While a seek is under way currentTime is where it is going, not where the picture is:
  // measuring drift then would seek again and again.
  const waiting =
    memo.seekAtMs !== null &&
    (element.seeking ||
      element.readyState < HAVE_CURRENT_DATA ||
      nowMs - memo.seekAtMs < SEEK_INTERVAL_MS);
  const step = correction(target, element.currentTime, element.paused, memo.streak);
  const seek = step.seek !== undefined && Number.isFinite(step.seek) && !waiting;
  if (seek) element.currentTime = step.seek as number;
  if (step.play === true) void element.play().catch(() => {});
  if (step.play === false) element.pause();
  const idle = step.seek === undefined && step.play === undefined;
  return {
    memo: { streak: waiting ? memo.streak : step.streak, seekAtMs: seek ? nowMs : memo.seekAtMs },
    black: target.kind === "black",
    idle,
  };
}

/** While the music stands still and the picture is right, how often it is looked at again. */
const STILL_CHECK_MS = 250;

export interface VideoPictureProps {
  /** The address `serveVideo` gave back; null while there is none. */
  url: string | null;
  /** The file's name, for the messages. */
  name: string;
  offsetSeconds: number;
  /** The length of the music; null while it is not known. */
  trackSeconds: number | null;
  /** Read on every animation frame. */
  clock: () => VideoClockInput;
  /** The file was not found when the project opened. */
  missing?: boolean;
  /** The shell would not serve the file. */
  refused?: boolean;
  /** Drawn over the picture, such as the Notes Overlay; left out while a problem is shown. */
  children?: ReactNode;
}

/**
 * A muted video that follows `clock`. It reads no store and calls no backend, so the video
 * window, which has neither, draws it from what it is sent.
 */
export function VideoPicture(props: VideoPictureProps) {
  const { url, name, offsetSeconds, trackSeconds, missing = false, refused = false } = props;
  const { t } = useTranslation();
  const [failed, setFailed] = useState<string | null>(null);
  const [black, setBlack] = useState(true);
  const element = useRef<HTMLVideoElement>(null);
  // Read through a ref: a new function on each render must not restart the loop.
  const clock = useRef(props.clock);
  clock.current = props.clock;
  const playable = url !== null && !missing;
  // An element that failed is left alone until a new address comes.
  const broken = url !== null && failed === url;

  // biome-ignore lint/correctness/useExhaustiveDependencies: a new address may play
  useEffect(() => setFailed(null), [url]);

  useEffect(() => {
    const video = element.current;
    if (!video || !playable || broken) return;
    const length = trackSeconds ?? Number.POSITIVE_INFINITY;
    let memo = FIRST_STEP;
    let frame = 0;
    let logged = false;
    // What the last full step saw: while the music stands still and the picture was right,
    // a frame only compares the clock with it, so a seek or a Play is still met at once.
    let seen: { status: string; position: number; at: number; idle: boolean } | null = null;
    const tick = () => {
      frame = requestAnimationFrame(tick);
      try {
        const now = Date.now();
        const input = clock.current();
        const still =
          seen !== null &&
          seen.idle &&
          input.status !== "playing" &&
          input.status === seen.status &&
          input.positionSamples === seen.position &&
          now - seen.at < STILL_CHECK_MS;
        if (!still) {
          const step = stepVideo(video, input, now, offsetSeconds, length, memo);
          memo = step.memo;
          seen = {
            status: input.status,
            position: input.positionSamples,
            at: now,
            idle: step.idle,
          };
          setBlack(step.black);
        }
      } catch (error) {
        // Once: the next frames would only repeat it.
        if (!logged) console.error(error);
        logged = true;
      }
    };
    frame = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(frame);
  }, [playable, broken, offsetSeconds, trackSeconds]);

  const problem = missing
    ? t("video.missing", { name })
    : refused || (url !== null && failed === url)
      ? t("video.cannotPlay", { name })
      : null;

  return (
    <div className="video-view" data-black={black || problem || !playable ? "true" : undefined}>
      {playable ? (
        <video
          ref={element}
          data-testid="video-view"
          className="video-element"
          src={url}
          muted
          playsInline
          preload="auto"
          onError={() => setFailed(url)}
        />
      ) : null}
      {problem ? (
        <p className="video-problem" role="alert">
          {problem}
        </p>
      ) : (
        props.children
      )}
    </div>
  );
}

/** The video of one slot of a track in the main window, with the Notes Overlay over it. */
export function VideoView({ trackId, slot }: { trackId: string; slot: VideoSlot }) {
  const { backend, transport } = useServices();
  const track = useDocument((state) => state.document.tracks.find((one) => one.id === trackId));
  const media = track?.media[slot] ?? null;
  const missing = useSession(
    (state) => media !== null && state.unverifiedPaths.includes(media.absolutePath),
  );
  const source = useVideoSource(trackId, slot);
  const music = useTrackMedia(trackId);
  const trackSeconds =
    music.status === "ready" ? music.analysis.frames / music.analysis.sampleRate : null;
  return (
    <VideoPicture
      url={source?.status === "ready" ? source.url : null}
      name={media ? backend.fileName(media.absolutePath) : ""}
      offsetSeconds={media?.offsetSeconds ?? 0}
      trackSeconds={trackSeconds}
      clock={() => transportClock(transport.getState(), trackId, Date.now())}
      missing={missing}
      refused={source?.status === "refused"}
    >
      <VideoNotes trackId={trackId} />
    </VideoPicture>
  );
}

function VideoNotes({ trackId }: { trackId: string }) {
  const settings = useSettings((state) => state.settings.video.notesOverlay);
  const doc = useDocument((state) => state.document);
  const { trackId: playing, positionSamples, sampleRate } = useTransportState();
  const track = doc.tracks.find((one) => one.id === trackId);
  if (!settings.enabled || !track) return null;
  const seconds = playing === trackId ? positionSamples / sampleRate : 0;
  return (
    <NotesOverlay
      cues={trackCues(doc, trackId, null)}
      seconds={seconds}
      frameRate={track.frameRate}
      cueTypes={doc.cueTypes}
      settings={settings}
    />
  );
}
