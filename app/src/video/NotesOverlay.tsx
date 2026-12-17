import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import {
  type Cue,
  type CueType,
  type FrameRate,
  MIN_OVERLAY_FONT_SIZE,
  type NotesOverlaySettings,
} from "../backend/port";
import { currentCueIndex } from "../document/cueQueries";
import { exactFps } from "../timecode/timecode";
import "./video.css";

const COLOURS = { black: "#000000", white: "#FFFFFF" } as const;
/** How much smaller each try is, while fitting. */
const FIT_STEP = 0.9;

/** The largest size from `start` down to 12 that `fits`; 12 when none does. */
export function fitFontSize(start: number, fits: (size: number) => boolean): number {
  let size = start;
  while (size > MIN_OVERLAY_FONT_SIZE && !fits(size)) {
    size = Math.max(MIN_OVERLAY_FONT_SIZE, Math.floor(size * FIT_STEP));
  }
  return size;
}

function frameAt(seconds: number, rate: FrameRate): number {
  const [frames, per] = exactFps(rate);
  // A hair over, so that a position that lands on a frame edge counts as that frame.
  return Math.floor((seconds * frames) / per + 1e-9);
}

/** The note of the cue just passed, large, over the picture. Draws nothing without one. */
export function NotesOverlay(props: {
  cues: readonly Cue[];
  seconds: number;
  frameRate: FrameRate;
  cueTypes: readonly CueType[];
  settings: NotesOverlaySettings;
}) {
  const { cues, seconds, frameRate, cueTypes, settings } = props;
  const ordered = useMemo(() => [...cues].sort((a, b) => a.frame - b.frame), [cues]);
  const passed = ordered[currentCueIndex(ordered, frameAt(seconds, frameRate))];
  const note = passed?.note.trim() ?? "";
  const text =
    passed && note !== ""
      ? settings.showCueId && passed.number !== null && passed.number !== ""
        ? `${passed.number} ${note}`
        : note
      : null;

  const box = useRef<HTMLDivElement>(null);
  const shown = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState(settings.fontSize);
  // Bumped when the box changes size, so the text is fitted again.
  const [resized, setResized] = useState(0);
  const visible = settings.enabled && text !== null;
  useEffect(() => {
    const outer = box.current;
    if (!visible || !outer || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() => setResized((n) => n + 1));
    observer.observe(outer);
    return () => observer.disconnect();
  }, [visible]);
  // biome-ignore lint/correctness/useExhaustiveDependencies: `resized` only asks for a new fit
  useLayoutEffect(() => {
    const outer = box.current;
    const inner = shown.current;
    if (!settings.fit || !outer || !inner || !visible) {
      setSize(settings.fontSize);
      return;
    }
    setSize(
      fitFontSize(settings.fontSize, (next) => {
        inner.style.fontSize = `${next}px`;
        return inner.scrollWidth <= outer.clientWidth && inner.scrollHeight <= outer.clientHeight;
      }),
    );
  }, [settings.fit, settings.fontSize, text, visible, resized]);

  if (!settings.enabled || text === null || !passed) return null;
  const color =
    settings.color === "cueType"
      ? (cueTypes.find((type) => type.id === passed.typeId)?.color ?? COLOURS.white)
      : COLOURS[settings.color];
  return (
    <div
      ref={box}
      className="notes-overlay"
      data-testid="notes-overlay"
      data-align={settings.align}
    >
      <div
        ref={shown}
        className="notes-overlay-text"
        data-testid="notes-overlay-text"
        style={{ color, backgroundColor: settings.background, fontSize: `${size}px` }}
      >
        {text}
      </div>
    </div>
  );
}
