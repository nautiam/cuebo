import { useEffect } from "react";
import { create } from "zustand";

interface Known {
  url: string;
  /** null: still reading, or the file gave no length. */
  seconds: number | null;
}

const useDurations = create<{ byPath: Record<string, Known> }>(() => ({ byPath: {} }));

let makeProbe = () => document.createElement("video");

/** For tests: what reads the metadata in place of a real video element. */
export function setVideoProbe(make: () => HTMLVideoElement): void {
  makeProbe = make;
}

export function forgetVideoDurations(): void {
  useDurations.setState({ byPath: {} });
}

function put(path: string, known: Known): void {
  useDurations.setState((state) => ({ byPath: { ...state.byPath, [path]: known } }));
}

function probe(path: string, url: string): void {
  put(path, { url, seconds: null });
  const video = makeProbe();
  const finish = (seconds: number | null) => {
    video.removeEventListener("loadedmetadata", onLoaded);
    video.removeEventListener("error", onError);
    video.removeAttribute("src");
    if (useDurations.getState().byPath[path]?.url === url) put(path, { url, seconds });
  };
  const onLoaded = () => {
    const seconds = video.duration;
    // A stream that never ends reports Infinity.
    finish(Number.isFinite(seconds) && seconds > 0 ? seconds : null);
  };
  const onError = () => finish(null);
  video.addEventListener("loadedmetadata", onLoaded);
  video.addEventListener("error", onError);
  video.preload = "metadata";
  video.muted = true;
  video.setAttribute("src", url);
}

/** The length of the video at `path` in seconds, read once from `url`; null until known. */
export function useVideoDuration(path: string | null, url: string | null): number | null {
  const known = useDurations((state) => (path ? state.byPath[path] : undefined));
  useEffect(() => {
    if (!path || !url) return;
    const current = useDurations.getState().byPath[path];
    if (current && (current.url === url || current.seconds !== null)) return;
    probe(path, url);
  }, [path, url]);
  return known?.seconds ?? null;
}
