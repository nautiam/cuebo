import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { Track, VideoSlot } from "../backend/port";
import { trackCues } from "../document/cueQueries";
import { useDocument } from "../document/store";
import { trackLength } from "../project/mediaCache";
import { useSession } from "../project/session";
import { useServices } from "../services";
import { useSettings } from "../settings/store";
import { useTransportState } from "../transport/hooks";
import type { TransportState } from "../transport/port";
import { correction, type VideoClockInput, videoTarget } from "./clock";
import { NotesOverlay } from "./NotesOverlay";
import { useVideoSource } from "./sources";
import "./video.css";

/** The slot the video area shows for a track: Video 1, or Video 2 when Video 1 is hidden or empty. */
export function shownSlot(track: Track | undefined): VideoSlot | null {
  for (const slot of ["aux1", "aux2"] as const) {
    const media = track?.media[slot];
    if (media && !media.hidden) return slot;
  }
  return null;
}

/** The engine's moment of hearing, once the transport carries it; until then the page's clock. */
function clockInput(state: TransportState, trackId: string, nowMs: number): VideoClockInput {
  const heard = (state as TransportState & { heardAtMs?: number | null }).heardAtMs;
  const ours = state.trackId === trackId;
  return {
    // Another track loaded: this video waits at its start, black.
    status: ours ? state.status : "stopped",
    positionSamples: ours ? state.positionSamples : 0,
    sampleRate: state.sampleRate,
    heardAtMs: ours ? (heard ?? null) : null,
    receivedAtMs: nowMs,
  };
}

/** Moves the element one step towards where the music is; hands back the drift count. */
export function stepVideo(
  element: HTMLVideoElement,
  input: VideoClockInput,
  nowMs: number,
  offsetSeconds: number,
  trackSeconds: number,
  streak: number,
): { streak: number; black: boolean } {
  const duration = Number.isFinite(element.duration) ? element.duration : null;
  const target = videoTarget(input, nowMs, offsetSeconds, duration, trackSeconds);
  const step = correction(target, element.currentTime, element.paused, streak);
  if (step.seek !== undefined) element.currentTime = step.seek;
  if (step.play === true) void element.play().catch(() => {});
  if (step.play === false) element.pause();
  return { streak: step.streak, black: target.kind === "black" };
}

/**
 * The video of one slot of a track, muted, following the transport. `overlay` is "notes" in the
 * main window; the video window adds its own overlays around it.
 */
export function VideoView(props: {
  trackId: string;
  slot: VideoSlot;
  overlay: "notes" | "window";
}) {
  const { trackId, slot } = props;
  const { t } = useTranslation();
  const { backend, transport } = useServices();
  const track = useDocument((state) => state.document.tracks.find((one) => one.id === trackId));
  const media = track?.media[slot] ?? null;
  const missing = useSession(
    (state) => media !== null && state.unverifiedPaths.includes(media.absolutePath),
  );
  const source = useVideoSource(trackId, slot);
  const [failed, setFailed] = useState<string | null>(null);
  const [black, setBlack] = useState(true);
  const element = useRef<HTMLVideoElement>(null);
  const offset = media?.offsetSeconds ?? 0;
  const url = source?.status === "ready" ? source.url : null;

  // biome-ignore lint/correctness/useExhaustiveDependencies: a new address may play
  useEffect(() => setFailed(null), [url]);

  useEffect(() => {
    const video = element.current;
    if (!video || !url) return;
    let streak = 0;
    let frame = 0;
    const tick = () => {
      const now = Date.now();
      const length = trackLength(trackId);
      const seconds = length ? length.frames / length.sampleRate : Number.POSITIVE_INFINITY;
      const step = stepVideo(
        video,
        clockInput(transport.getState(), trackId, now),
        now,
        offset,
        seconds,
        streak,
      );
      streak = step.streak;
      setBlack(step.black);
      frame = requestAnimationFrame(tick);
    };
    frame = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(frame);
  }, [url, trackId, offset, transport]);

  const name = media ? backend.fileName(media.absolutePath) : "";
  const problem = missing
    ? t("video.missing", { name })
    : source?.status === "refused" || failed === url
      ? t("video.cannotPlay", { name })
      : null;

  return (
    <div className="video-view" data-black={black || problem ? "true" : undefined}>
      {url && !missing ? (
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
        <VideoNotes trackId={trackId} />
      )}
    </div>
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
