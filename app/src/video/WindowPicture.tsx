import { useEffect, useRef, useState } from "react";
import { correction, type VideoClockInput, videoTarget } from "./clock";

/**
 * The video, muted, following `clock`. A stand-in until the main window's picture can be shared
 * without its stores; it knows nothing of the project.
 */
export function WindowPicture(props: {
  url: string;
  offsetSeconds: number;
  /** 0 while the music's length is not known. */
  trackSeconds: number;
  clock: () => VideoClockInput;
  onError: () => void;
}) {
  const { url, offsetSeconds, trackSeconds, clock, onError } = props;
  const element = useRef<HTMLVideoElement>(null);
  const [black, setBlack] = useState(true);
  const current = useRef(clock);
  current.current = clock;

  useEffect(() => {
    const video = element.current;
    if (!video) return;
    let streak = 0;
    let frame = 0;
    const tick = () => {
      const now = Date.now();
      const duration = Number.isFinite(video.duration) ? video.duration : null;
      const length = trackSeconds > 0 ? trackSeconds : Number.POSITIVE_INFINITY;
      const target = videoTarget(current.current(), now, offsetSeconds, duration, length);
      const step = correction(target, video.currentTime, video.paused, streak);
      if (step.seek !== undefined) video.currentTime = step.seek;
      if (step.play === true) void video.play().catch(() => {});
      if (step.play === false) video.pause();
      streak = step.streak;
      setBlack(target.kind === "black");
      frame = requestAnimationFrame(tick);
    };
    frame = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(frame);
  }, [offsetSeconds, trackSeconds]);

  return (
    <video
      ref={element}
      data-testid="video-window-picture"
      className="video-window-picture"
      data-black={black ? "true" : undefined}
      src={url}
      muted
      playsInline
      preload="auto"
      onError={onError}
    />
  );
}
