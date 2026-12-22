import type { KeyboardEvent, PointerEvent } from "react";
import { useTranslation } from "react-i18next";
import { updateSection, useSettings } from "../settings/store";
import { trackPointer } from "../timeline/hooks";

const MIN_WIDTH = 300;
const MAX_WIDTH = 720;
const KEY_STEP = 16;

const clampWidth = (width: number) => Math.round(Math.min(MAX_WIDTH, Math.max(MIN_WIDTH, width)));

/** The edge between the waveform and the cue list on the right; drag it, or use the left and right keys. */
export function SideDivider() {
  const { t } = useTranslation();
  const width = useSettings((state) => state.settings.layout.sideWidth);
  const save = (next: number) => void updateSection("layout", { sideWidth: next });

  const drag = (event: PointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    event.preventDefault();
    const shell = event.currentTarget.closest<HTMLElement>(".shell");
    const side = shell?.querySelector('[data-testid="side-panel"]')?.getBoundingClientRect();
    if (!shell || !side) return;
    const show = (value: number) => shell.style.setProperty("--side-width", `${value}px`);
    let next = width;
    const cancelOnEscape = (key: globalThis.KeyboardEvent) => {
      if (key.key !== "Escape") return;
      key.preventDefault();
      key.stopPropagation();
      window.removeEventListener("keydown", cancelOnEscape, true);
      stop();
      show(width);
    };
    // The grid follows the pointer without a render; the setting is written on release.
    const stop = trackPointer(
      (move) => {
        next = clampWidth(side.right - move.clientX);
        show(next);
      },
      (end) => {
        window.removeEventListener("keydown", cancelOnEscape, true);
        if (end.type === "pointercancel") next = width;
        show(next);
        if (next !== width) save(next);
      },
    );
    window.addEventListener("keydown", cancelOnEscape, true);
  };

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const step = event.key === "ArrowLeft" ? KEY_STEP : event.key === "ArrowRight" ? -KEY_STEP : 0;
    if (step === 0) return;
    event.preventDefault();
    event.stopPropagation();
    save(clampWidth(width + step));
  };

  return (
    // biome-ignore lint/a11y/useSemanticElements: a drag handle, not a rule between sections
    <div
      role="separator"
      tabIndex={0}
      aria-orientation="vertical"
      aria-label={t("layout.resizeSide")}
      aria-valuemin={MIN_WIDTH}
      aria-valuemax={MAX_WIDTH}
      aria-valuenow={width}
      className="panel-divider panel-divider-vertical"
      onPointerDown={drag}
      onKeyDown={onKeyDown}
    />
  );
}
