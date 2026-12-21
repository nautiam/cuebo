import { useCallback, useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import logo from "../assets/brand/cuebo-corner-logo.svg";
import type { Cue, CueType, EngineTransportState, Language } from "../backend/port";
import { countdown } from "../cues/countdown";
import { formatCountdown } from "../document/cueQueries";
import { initI18n } from "../i18n";
import { comboOf } from "../shortcuts/keymap";
import { formatTimecode, frameAtSample, timecodeFromFrameNumber } from "../timecode/timecode";
import type { VideoClockInput } from "./clock";
import { cornerLogoBox } from "./cornerLogo";
import { NotesOverlay } from "./NotesOverlay";
import { VideoPicture } from "./VideoView";
import type { FeedCue, VideoFeed, VideoWindowSource } from "./windowBridge";
import "./videoWindow.css";

interface Heard {
  state: EngineTransportState;
  receivedAtMs: number;
}

const asCue = (cue: FeedCue, trackId: string): Cue => ({
  ...cue,
  trackId,
  fadeUp: null,
  fadeDown: null,
  fadeToNext: false,
  trigger: null,
  osc: "",
  command: "",
});

const asCueType = ({ id, color }: { id: string; color: string }): CueType => ({
  id,
  name: "",
  color,
  hidden: false,
  locked: false,
  osc: "",
});

/** The engine's report for this feed's track, or a track still at its start. */
export function windowClock(heard: Heard | null, trackId: string | null): VideoClockInput {
  const state = heard?.state;
  const ours = state !== undefined && trackId !== null && state.trackId === trackId;
  return {
    status: ours ? state.status : "stopped",
    positionSamples: ours ? state.positionSamples : 0,
    sampleRate: state?.sampleRate ?? 48000,
    heardAtMs: ours ? state.heardAtMs : null,
    receivedAtMs: heard?.receivedAtMs ?? 0,
  };
}

/** Where the music is now, in its samples. */
function positionAt(clock: VideoClockInput, nowMs: number): number {
  if (clock.status !== "playing") return clock.positionSamples;
  const since = nowMs - (clock.heardAtMs ?? clock.receivedAtMs);
  return clock.positionSamples + Math.round((since * clock.sampleRate) / 1000);
}

/** A redraw each frame while the music plays, for the timecode and the countdown. */
function useNow(running: boolean): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!running) {
      setNow(Date.now());
      return;
    }
    let frame = 0;
    const tick = () => {
      setNow(Date.now());
      frame = requestAnimationFrame(tick);
    };
    frame = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(frame);
  }, [running]);
  return now;
}

const windowSize = () => ({ width: window.innerWidth, height: window.innerHeight });

function useWindowSize(): { width: number; height: number } {
  const [size, setSize] = useState(windowSize);
  useEffect(() => {
    const onResize = () => setSize(windowSize());
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, []);
  return size;
}

/**
 * The second window. It shows what the main window sends and follows the engine's own
 * transport, so it holds no project and has nothing that could change one.
 */
export function VideoWindow({ source }: { source: VideoWindowSource | null }) {
  const { t } = useTranslation();
  const [feed, setFeed] = useState<VideoFeed | null>(null);
  const [heard, setHeard] = useState<Heard | null>(null);
  const [fullscreen, setFullscreen] = useState(false);
  const size = useWindowSize();

  useEffect(() => {
    if (!source) return;
    let stopped = false;
    const stops = [
      source.onFeed((next) => setFeed(next)),
      source.onTransport((state) => setHeard({ state, receivedAtMs: Date.now() })),
      source.onFullscreen(setFullscreen),
    ];
    source.state().then(
      (first) => {
        if (stopped) return;
        // An event that came first is newer than this.
        setFeed((current) => current ?? first.feed);
        if (first.transport) {
          const state = first.transport;
          setHeard((current) => current ?? { state, receivedAtMs: Date.now() });
        }
        setFullscreen(first.fullscreen);
      },
      // The next feed and transport events still come.
      (reason) => console.error("video_window_state", reason),
    );
    return () => {
      stopped = true;
      for (const stop of stops) stop();
    };
  }, [source]);

  const language = feed?.language;
  useEffect(() => {
    if (language === "en" || language === "vi") initI18n(language as Language);
  }, [language]);

  const toggle = useCallback(
    (on?: boolean) => {
      if (!source) return;
      const next = on ?? !fullscreen;
      source
        .setFullscreen(next)
        .then(setFullscreen, (reason) => console.error("video_window_set_fullscreen", reason));
    },
    [source, fullscreen],
  );

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.ctrlKey || event.metaKey || event.altKey) return;
      const combo = comboOf(event, false);
      if (combo === "F" || combo === "Shift+F") toggle();
      else if (event.key === "Escape") toggle(false);
    };
    const onDoubleClick = () => toggle();
    window.addEventListener("keydown", onKey);
    window.addEventListener("dblclick", onDoubleClick);
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("dblclick", onDoubleClick);
    };
  }, [toggle]);

  const trackId = feed?.trackId ?? null;
  const clock = windowClock(heard, trackId);
  const now = useNow(clock.status === "playing");
  const position = positionAt(clock, now);
  const cues = useMemo(
    () => (feed && trackId ? feed.cues.map((cue) => asCue(cue, trackId)) : []),
    [feed, trackId],
  );
  const cueTypes = useMemo(() => feed?.cueTypes.map(asCueType) ?? [], [feed]);
  const getClock = useCallback(() => windowClock(heard, trackId), [heard, trackId]);

  const video = feed?.video ?? null;
  const rate = feed?.frameRate ?? "25";
  const showTimecode = feed !== null && trackId !== null && feed.windowOverlay.timecode;
  const times =
    feed && trackId && feed.windowOverlay.countdown
      ? countdown(cues, position, clock.sampleRate, rate)
      : null;

  return (
    <div
      className="video-window"
      data-testid="video-window"
      data-fullscreen={fullscreen ? "true" : undefined}
    >
      {video ? (
        <VideoPicture
          url={video.missing || video.refused ? null : video.url}
          name={video.name}
          offsetSeconds={video.offsetSeconds}
          trackSeconds={feed && feed.trackSeconds > 0 ? feed.trackSeconds : null}
          clock={getClock}
          missing={video.missing}
          refused={video.refused}
        >
          {feed?.notesOverlay.enabled ? (
            <NotesOverlay
              cues={cues}
              seconds={position / clock.sampleRate}
              frameRate={rate}
              cueTypes={cueTypes}
              settings={feed.notesOverlay}
            />
          ) : null}
        </VideoPicture>
      ) : (
        <p className="video-window-message">{t("videoWindow.none")}</p>
      )}
      {feed?.windowOverlay.logo ? (
        <img
          className="video-window-logo"
          data-testid="video-window-logo"
          src={logo}
          alt=""
          draggable={false}
          style={cornerLogoBox(size.width, size.height)}
        />
      ) : null}
      {showTimecode || times ? (
        <div className="video-window-bar tabular">
          {showTimecode ? (
            <span data-testid="video-window-timecode">
              {formatTimecode(
                timecodeFromFrameNumber(
                  frameAtSample(position, clock.sampleRate, rate) + feed.offsetFrames,
                  rate,
                ),
              )}
            </span>
          ) : null}
          {times ? (
            <span data-testid="video-window-countdown">
              {times.next
                ? t("videoWindow.next", {
                    label: times.next.cue.label || times.next.cue.number || "",
                    time: formatCountdown(times.next.seconds),
                  })
                : "–"}
            </span>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}
