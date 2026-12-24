import { act, renderHook } from "@testing-library/react";
import { createElement, type ReactNode } from "react";
import { beforeEach, expect, test, vi } from "vitest";
import { MemoryBackend } from "../backend/memory";
import { boot, ServicesProvider } from "../services";
import { sampleProject } from "../test/app";
import { useVideoServing, useVideoSource } from "../video/sources";
import {
  forgetVideoDurations,
  readVideoDurationAgain,
  setVideoProbe,
  useVideoDuration,
} from "./videoDuration";

interface Probe {
  video: HTMLVideoElement;
  url: string;
}

let probes: Probe[] = [];

beforeEach(() => {
  forgetVideoDurations();
  probes = [];
  setVideoProbe(() => {
    const video = document.createElement("video");
    // jsdom has no media loading.
    video.load = () => {};
    probes.push({
      video,
      get url() {
        return video.getAttribute("src") ?? "";
      },
    });
    return video;
  });
});

function loaded(probe: Probe | undefined, duration: number) {
  if (!probe) throw new Error("no probe");
  Object.defineProperty(probe.video, "duration", { configurable: true, value: duration });
  act(() => {
    probe.video.dispatchEvent(new Event("loadedmetadata"));
  });
}

test("the length comes from the video's metadata, read once for each file", () => {
  const first = renderHook(() => useVideoDuration("/v/a.mp4", "media://a"));
  expect(first.result.current).toBeNull();
  expect(probes).toHaveLength(1);
  expect(probes[0]?.video.preload).toBe("metadata");
  expect(probes[0]?.url).toBe("media://a");
  loaded(probes[0], 12.5);
  expect(first.result.current).toBe(12.5);
  const second = renderHook(() => useVideoDuration("/v/a.mp4", "media://a"));
  expect(second.result.current).toBe(12.5);
  expect(probes).toHaveLength(1);
});

test("an error or a length that is not a number leaves it unknown", () => {
  const broken = renderHook(() => useVideoDuration("/v/b.mp4", "media://b"));
  act(() => {
    probes[0]?.video.dispatchEvent(new Event("error"));
  });
  expect(broken.result.current).toBeNull();
  const live = renderHook(() => useVideoDuration("/v/c.mp4", "media://c"));
  loaded(probes[1], Number.POSITIVE_INFINITY);
  expect(live.result.current).toBeNull();
});

test("no address yet reads nothing, and a new address for the same file reads again", () => {
  const { result, rerender } = renderHook(({ url }) => useVideoDuration("/v/d.mp4", url), {
    initialProps: { url: null as string | null },
  });
  expect(probes).toHaveLength(0);
  rerender({ url: "media://d?v=1" });
  act(() => {
    probes[0]?.video.dispatchEvent(new Event("error"));
  });
  rerender({ url: "media://d?v=2" });
  expect(probes).toHaveLength(2);
  loaded(probes[1], 30);
  expect(result.current).toBe(30);
});

test("a probe stops its load when done, and gives up after 10 s", () => {
  vi.useFakeTimers();
  try {
    const read = renderHook(() => useVideoDuration("/v/slow.mp4", "media://slow"));
    const probe = probes[0];
    if (!probe) throw new Error("no probe");
    const load = vi.spyOn(probe.video, "load").mockImplementation(() => {});
    act(() => {
      vi.advanceTimersByTime(9_999);
    });
    expect(probe.url).toBe("media://slow");
    act(() => {
      vi.advanceTimersByTime(1);
    });
    // The address is taken away and the load stopped, so the element can go.
    expect(probe.video.hasAttribute("src")).toBe(false);
    expect(load).toHaveBeenCalledTimes(1);
    expect(read.result.current).toBeNull();
    // Metadata that comes too late is not taken.
    loaded(probe, 30);
    expect(read.result.current).toBeNull();

    const quick = renderHook(() => useVideoDuration("/v/quick.mp4", "media://quick"));
    const second = probes[1];
    if (!second) throw new Error("no probe");
    const stop = vi.spyOn(second.video, "load").mockImplementation(() => {});
    loaded(second, 8);
    expect(quick.result.current).toBe(8);
    expect(stop).toHaveBeenCalledTimes(1);
  } finally {
    vi.useRealTimers();
  }
});

test("a length to be read again stays until a new address gives it", () => {
  const shown = renderHook(({ url }) => useVideoDuration("/v/a.mp4", url), {
    initialProps: { url: "media://1" },
  });
  loaded(probes[0], 10);
  act(() => readVideoDurationAgain("/v/a.mp4"));
  expect(shown.result.current).toBe(10);
  shown.rerender({ url: "media://2" });
  loaded(probes[1], 20);
  expect(shown.result.current).toBe(20);
  // The same file at yet another address is not read once more.
  shown.rerender({ url: "media://3" });
  expect(probes).toHaveLength(2);
});

test("a read of the old address that ends late does not pass for the new length", () => {
  const shown = renderHook(({ url }) => useVideoDuration("/v/a.mp4", url), {
    initialProps: { url: "media://1" },
  });
  act(() => readVideoDurationAgain("/v/a.mp4"));
  loaded(probes[0], 10);
  shown.rerender({ url: "media://2" });
  expect(probes).toHaveLength(2);
  loaded(probes[1], 20);
  expect(shown.result.current).toBe(20);
});

async function openVideo() {
  const backend = new MemoryBackend();
  const doc = sampleProject(["/m/a.wav"]);
  const [track] = doc.tracks;
  if (!track) throw new Error("no track");
  const slot = { relativePath: null, offsetSeconds: 0, hidden: false, gainDb: 0, muted: false };
  track.media.aux1 = { ...slot, absolutePath: "/v/a.mp4" };
  backend.seedProject("/shows/a.cuebo", doc);
  const services = await boot(backend, "en");
  const { lifecycle } = services;
  const open = () => act(() => lifecycle.openProject("/shows/a.cuebo"));
  await open();
  const wrapper = ({ children }: { children: ReactNode }) =>
    createElement(ServicesProvider, { value: services }, children);
  const shown = renderHook(
    () => {
      useVideoServing();
      const source = useVideoSource(track.id, "aux1");
      return useVideoDuration("/v/a.mp4", source?.status === "ready" ? source.url : null);
    },
    { wrapper },
  );
  await vi.waitFor(() => expect(probes).toHaveLength(1));
  loaded(probes[0], 10);
  expect(shown.result.current).toBe(10);
  return { lifecycle, open, shown };
}

test("a video changed on disk has its new length once the project is opened again", async () => {
  const { open, shown } = await openVideo();
  await open();
  await vi.waitFor(() => expect(probes).toHaveLength(2));
  loaded(probes[1], 20);
  expect(shown.result.current).toBe(20);
});

test.each(["newProject", "closeToStart"] as const)("%s forgets the lengths", async (leave) => {
  const { lifecycle, shown } = await openVideo();
  await act(() => lifecycle[leave]());
  expect(shown.result.current).toBeNull();
});
