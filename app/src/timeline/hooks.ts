import { type RefObject, useEffect, useLayoutEffect, useState } from "react";
import { readTheme } from "./paint";

export interface Size {
  width: number;
  height: number;
}

export function useElementSize(ref: RefObject<Element | null>): Size {
  const [size, setSize] = useState<Size>({ width: 0, height: 0 });
  useLayoutEffect(() => {
    const element = ref.current;
    if (!element || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(([entry]) => {
      if (!entry) return;
      const { width, height } = entry.contentRect;
      setSize((old) => (old.width === width && old.height === height ? old : { width, height }));
    });
    observer.observe(element);
    return () => observer.disconnect();
  }, [ref]);
  return size;
}

/** Changes when the window moves to a screen with another pixel density. */
export function usePixelRatio(): number {
  const [ratio, setRatio] = useState(() => window.devicePixelRatio || 1);
  useEffect(() => {
    if (!window.matchMedia) return;
    const query = window.matchMedia(`(resolution: ${ratio}dppx)`);
    const update = () => setRatio(window.devicePixelRatio || 1);
    query.addEventListener("change", update);
    return () => query.removeEventListener("change", update);
  }, [ratio]);
  return ratio;
}

/** The font for canvas text, given again once loaded: canvas text does not wait for a web font. */
export function useCanvasFont(): { font: string } {
  const [font, setFont] = useState(() => ({ font: readTheme(document.documentElement).font }));
  useEffect(() => {
    let live = true;
    document.fonts?.load(font.font).then(
      () => live && setFont({ font: font.font }),
      () => {},
    );
    return () => {
      live = false;
    };
  }, [font.font]);
  return font;
}

/** Follows the pointer until its release; `onEnd` gets the pointerup or the pointercancel. */
export function trackPointer(
  onMove: (event: PointerEvent) => void,
  onEnd?: (event: PointerEvent) => void,
): () => void {
  const stop = () => {
    window.removeEventListener("pointermove", onMove);
    window.removeEventListener("pointerup", end);
    window.removeEventListener("pointercancel", end);
  };
  const end = (event: PointerEvent) => {
    stop();
    onEnd?.(event);
  };
  window.addEventListener("pointermove", onMove);
  window.addEventListener("pointerup", end);
  window.addEventListener("pointercancel", end);
  // Lets go without an end: for a drag whose owner is gone.
  return stop;
}
