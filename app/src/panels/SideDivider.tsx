import { type KeyboardEvent, type PointerEvent, useLayoutEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { updateSection, useSettings } from "../settings/store";
import { trackPointer } from "../timeline/hooks";

const MIN_WIDTH = 300;
const MAX_WIDTH = 720;
const KEY_STEP = 16;

const clampWidth = (width: number, max: number) =>
  Math.round(Math.min(max, Math.max(MIN_WIDTH, width)));

// The grid gives the waveform at least 400 px, so a narrow window holds a narrower panel than the setting.
function roomFor(shell: HTMLElement | null | undefined) {
  const tracks =
    shell?.querySelector('[data-testid="track-panel"]')?.getBoundingClientRect().width ?? 0;
  const room = (shell?.clientWidth ?? 0) - tracks - 400;
  if (!shell?.clientWidth || Number.isNaN(room)) return MAX_WIDTH;
  return Math.max(MIN_WIDTH, Math.min(MAX_WIDTH, room));
}

/** The edge between the waveform and the cue list on the right; drag it, or use the left and right keys. */
export function SideDivider() {
  const { t } = useTranslation();
  const width = useSettings((state) => state.settings.layout.sideWidth);
  const save = (next: number) => void updateSection("layout", { sideWidth: next });
  const self = useRef<HTMLDivElement>(null);
  const [max, setMax] = useState(MAX_WIDTH);
  const measure = () => {
    const room = roomFor(self.current?.closest<HTMLElement>(".shell"));
    setMax(room);
    return room;
  };
  // biome-ignore lint/correctness/useExhaustiveDependencies: measure reads only the DOM
  useLayoutEffect(() => {
    measure();
    window.addEventListener("resize", measure);
    return () => window.removeEventListener("resize", measure);
  }, []);

  const drag = (event: PointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    event.preventDefault();
    // Without the default the webview gives no focus, and the arrow keys would go elsewhere.
    const handle = event.currentTarget;
    handle.focus();
    const shell = handle.closest<HTMLElement>(".shell");
    const side = shell?.querySelector('[data-testid="side-panel"]')?.getBoundingClientRect();
    if (!shell || !side) return;
    const show = (value: number) => shell.style.setProperty("--side-width", `${value}px`);
    const room = measure();
    let next = width;
    let moved = false;
    const cancelOnEscape = (key: globalThis.KeyboardEvent) => {
      if (key.key !== "Escape") return;
      key.preventDefault();
      key.stopPropagation();
      window.removeEventListener("keydown", cancelOnEscape, true);
      stop();
      show(width);
      if (moved) handle.blur();
    };
    // The grid follows the pointer without a render; the setting is written on release.
    const stop = trackPointer(
      (move) => {
        moved = true;
        next = clampWidth(side.right - move.clientX, room);
        show(next);
      },
      (end) => {
        window.removeEventListener("keydown", cancelOnEscape, true);
        if (end.type === "pointercancel") next = width;
        show(next);
        if (next !== width) save(next);
        // A click keeps the keyboard for the arrows; after a drag they go back to the shortcuts.
        if (moved) handle.blur();
      },
    );
    window.addEventListener("keydown", cancelOnEscape, true);
  };

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.shiftKey || event.altKey || event.ctrlKey || event.metaKey) return;
    const step = event.key === "ArrowLeft" ? KEY_STEP : event.key === "ArrowRight" ? -KEY_STEP : 0;
    if (step === 0) return;
    event.preventDefault();
    event.stopPropagation();
    const room = measure();
    save(clampWidth(Math.min(width, room) + step, room));
  };

  return (
    // biome-ignore lint/a11y/useSemanticElements: a drag handle, not a rule between sections
    <div
      ref={self}
      role="separator"
      tabIndex={0}
      aria-orientation="vertical"
      aria-label={t("layout.resizeSide")}
      aria-valuemin={MIN_WIDTH}
      aria-valuemax={max}
      aria-valuenow={Math.min(width, max)}
      className="panel-divider panel-divider-vertical"
      onPointerDown={drag}
      onKeyDown={onKeyDown}
    />
  );
}
