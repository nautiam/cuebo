import { act, renderHook } from "@testing-library/react";
import { beforeEach, expect, test } from "vitest";
import { forgetVideoDurations, setVideoProbe, useVideoDuration } from "./videoDuration";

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
