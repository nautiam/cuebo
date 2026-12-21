import { act, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { DEFAULT_VIDEO_SETTINGS, type EngineTransportState } from "../backend/port";
import { useDocument } from "../document/store";
import { initI18n } from "../i18n";
import { VideoWindow, windowClock } from "./VideoWindow";
import { isVideoWindow } from "./view";
import type { VideoFeed, VideoWindowSource, VideoWindowState } from "./windowBridge";

const feed: VideoFeed = {
  trackId: "t1",
  video: {
    url: "http://127.0.0.1:4100/tok/t1/aux1?v=1",
    name: "a.mp4",
    offsetSeconds: 0,
    missing: false,
    refused: false,
  },
  trackSeconds: 60,
  frameRate: "25",
  offsetFrames: 25 * 3600,
  cues: [
    { id: "c1", frame: 25, typeId: "light", label: "Intro", number: "1", note: "House out" },
    { id: "c2", frame: 250, typeId: "light", label: "Verse", number: "2", note: "" },
  ],
  cueTypes: [{ id: "light", color: "#F2B33D" }],
  notesOverlay: { ...DEFAULT_VIDEO_SETTINGS.notesOverlay, enabled: true, fit: false },
  windowOverlay: { timecode: true, countdown: true, logo: true },
  language: "en",
};

const paused = (positionSamples: number, trackId = "t1"): EngineTransportState => ({
  seq: 1,
  status: "paused",
  trackId,
  positionSamples,
  sampleRate: 48000,
  driver: "app",
  heardAtMs: null,
  loop: null,
});

function fakeSource(first: Partial<VideoWindowState> = {}) {
  let onFeed: ((feed: VideoFeed) => void) | null = null;
  let onTransport: ((state: EngineTransportState) => void) | null = null;
  let onFullscreen: ((on: boolean) => void) | null = null;
  const source: VideoWindowSource = {
    state: vi.fn(async () => ({ feed, transport: paused(48000 * 2), fullscreen: false, ...first })),
    onFeed: (handler) => {
      onFeed = handler;
      return () => {
        onFeed = null;
      };
    },
    onTransport: (handler) => {
      onTransport = handler;
      return () => {
        onTransport = null;
      };
    },
    onFullscreen: (handler) => {
      onFullscreen = handler;
      return () => {
        onFullscreen = null;
      };
    },
    setFullscreen: vi.fn(async (on: boolean) => on),
  };
  return {
    source,
    fullscreen: (on: boolean) => act(() => onFullscreen?.(on)),
    feed: (next: VideoFeed) => act(() => onFeed?.(next)),
    transport: (next: EngineTransportState) => act(() => onTransport?.(next)),
  };
}

beforeEach(() => {
  initI18n("en");
  // jsdom has no media playback.
  vi.spyOn(HTMLMediaElement.prototype, "play").mockResolvedValue(undefined);
  vi.spyOn(HTMLMediaElement.prototype, "pause").mockImplementation(() => {});
});

test("the video window is built from the shell's state and the transport, not the project", async () => {
  const before = useDocument.getState().document;
  const shell = fakeSource();
  render(<VideoWindow source={shell.source} />);
  const picture = await screen.findByTestId("video-view");
  expect(picture.getAttribute("src")).toBe(feed.video?.url);
  expect((picture as HTMLVideoElement).muted).toBe(true);
  // Two seconds in, an hour of offset: the timecode the main window shows.
  expect(screen.getByTestId("video-window-timecode").textContent).toBe("01:00:02:00");
  expect(screen.getByText("1 House out")).toBeTruthy();
  expect(screen.getByTestId("video-window-countdown").textContent).toBe("Verse in 8.0s");

  shell.transport(paused(48000 * 11));
  expect(screen.getByTestId("video-window-timecode").textContent).toBe("01:00:11:00");
  expect(screen.getByTestId("video-window-countdown").textContent).toBe("–");

  shell.feed({
    ...feed,
    video: {
      ...(feed.video as NonNullable<VideoFeed["video"]>),
      url: "http://127.0.0.1:4100/tok/t2/aux1?v=2",
    },
  });
  expect(screen.getByTestId("video-view").getAttribute("src")).toContain("/t2/aux1?v=2");
  // The main window's document was never needed, nor touched.
  expect(useDocument.getState().document).toBe(before);
});

test("each overlay can be turned off", async () => {
  const shell = fakeSource({
    feed: {
      ...feed,
      windowOverlay: { timecode: false, countdown: false, logo: false },
      notesOverlay: { ...feed.notesOverlay, enabled: false },
    },
  });
  render(<VideoWindow source={shell.source} />);
  await screen.findByTestId("video-view");
  expect(screen.queryByTestId("video-window-timecode")).toBeNull();
  expect(screen.queryByTestId("video-window-countdown")).toBeNull();
  expect(screen.queryByText("1 House out")).toBeNull();
  expect(screen.queryByTestId("video-window-logo")).toBeNull();
});

test("the corner logo follows the window size, and a feed turns it off and on at once", async () => {
  const size = (width: number, height: number) =>
    act(() => {
      Object.assign(window, { innerWidth: width, innerHeight: height });
      window.dispatchEvent(new Event("resize"));
    });
  size(1920, 1080);
  const shell = fakeSource();
  render(<VideoWindow source={shell.source} />);
  const logo = await screen.findByTestId("video-window-logo");
  expect(logo.style.height).toBe("44px");
  expect(logo.style.right).toBe("96px");
  expect(logo.style.top).toBe("54px");
  size(1280, 720);
  expect(screen.getByTestId("video-window-logo").style.right).toBe("64px");
  shell.feed({ ...feed, windowOverlay: { ...feed.windowOverlay, logo: false } });
  expect(screen.queryByTestId("video-window-logo")).toBeNull();
  shell.feed(feed);
  expect(screen.getByTestId("video-window-logo")).toBeTruthy();
  size(1024, 768);
});

test("a missing video says so, and a track without one says that", async () => {
  const shell = fakeSource({
    feed: {
      ...feed,
      video: { url: "", name: "a.mp4", offsetSeconds: 0, missing: true, refused: false },
    },
  });
  render(<VideoWindow source={shell.source} />);
  expect((await screen.findByRole("alert")).textContent).toBe("Video file not found: a.mp4");
  expect(screen.queryByTestId("video-view")).toBeNull();
  shell.feed({
    ...feed,
    video: { url: "", name: "b.mov", offsetSeconds: 0, missing: false, refused: true },
  });
  expect(screen.getByRole("alert").textContent).toBe("Cannot play this video: b.mov");
  shell.feed({ ...feed, video: null, language: "vi" });
  await waitFor(() => expect(screen.getByText("Track này không có video")).toBeTruthy());
});

test("F and a double click toggle full screen, Esc leaves it", async () => {
  const shell = fakeSource();
  render(<VideoWindow source={shell.source} />);
  await screen.findByTestId("video-view");
  await act(async () => window.dispatchEvent(new KeyboardEvent("keydown", { key: "f" })));
  expect(shell.source.setFullscreen).toHaveBeenLastCalledWith(true);
  await act(async () => window.dispatchEvent(new MouseEvent("dblclick")));
  expect(shell.source.setFullscreen).toHaveBeenLastCalledWith(false);
  await act(async () => window.dispatchEvent(new KeyboardEvent("keydown", { key: "F" })));
  await act(async () => window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" })));
  expect(shell.source.setFullscreen).toHaveBeenLastCalledWith(false);
  // A shortcut of the main window is not this window's.
  await act(async () =>
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "f", ctrlKey: true })),
  );
  expect(shell.source.setFullscreen).toHaveBeenCalledTimes(4);
});

test("F is the key where F sits on a layout of another script, and the printed F on a Latin one", async () => {
  const shell = fakeSource();
  render(<VideoWindow source={shell.source} />);
  await screen.findByTestId("video-view");
  const press = (init: KeyboardEventInit) =>
    act(async () => window.dispatchEvent(new KeyboardEvent("keydown", init)));
  await press({ key: "а", code: "KeyF" });
  expect(shell.source.setFullscreen).toHaveBeenCalledTimes(1);
  // Dvorak: U sits where QWERTY has F, and F where it has Y.
  await press({ key: "u", code: "KeyF" });
  expect(shell.source.setFullscreen).toHaveBeenCalledTimes(1);
  await press({ key: "f", code: "KeyY" });
  expect(shell.source.setFullscreen).toHaveBeenCalledTimes(2);
  await press({ key: "F", code: "KeyF", shiftKey: true });
  await press({ key: "А", code: "KeyF", shiftKey: true });
  expect(shell.source.setFullscreen).toHaveBeenCalledTimes(4);
});

test("when the system leaves full screen, the window knows it", async () => {
  const shell = fakeSource({ fullscreen: true });
  render(<VideoWindow source={shell.source} />);
  const box = await screen.findByTestId("video-window");
  await waitFor(() => expect(box.dataset.fullscreen).toBe("true"));
  shell.fullscreen(false);
  expect(box.dataset.fullscreen).toBeUndefined();
  await act(async () => window.dispatchEvent(new KeyboardEvent("keydown", { key: "f" })));
  expect(shell.source.setFullscreen).toHaveBeenLastCalledWith(true);
});

test("a state or a full screen the shell will not give is logged, and the feed still comes", async () => {
  const error = vi.spyOn(console, "error").mockImplementation(() => {});
  const shell = fakeSource();
  shell.source.state = vi.fn(async () => {
    throw { code: "io", message: "gone" };
  });
  shell.source.setFullscreen = vi.fn(async () => {
    throw { code: "io", message: "no" };
  });
  render(<VideoWindow source={shell.source} />);
  await waitFor(() => expect(error).toHaveBeenCalledTimes(1));
  shell.feed(feed);
  expect(await screen.findByTestId("video-view")).toBeTruthy();
  await act(async () => window.dispatchEvent(new KeyboardEvent("keydown", { key: "f" })));
  expect(error).toHaveBeenCalledTimes(2);
  error.mockRestore();
});

test("another track in the transport keeps the video at its start", () => {
  const other = windowClock(
    { state: { ...paused(96000, "t2"), status: "playing" }, receivedAtMs: 5 },
    "t1",
  );
  expect(other).toMatchObject({ status: "stopped", positionSamples: 0, heardAtMs: null });
  const ours = windowClock(
    { state: { ...paused(96000), heardAtMs: 1234 } as EngineTransportState, receivedAtMs: 5 },
    "t1",
  );
  expect(ours).toMatchObject({
    status: "paused",
    positionSamples: 96000,
    heardAtMs: 1234,
    receivedAtMs: 5,
  });
});

test("only ?view=video is the video window", () => {
  expect(isVideoWindow("?view=video")).toBe(true);
  expect(isVideoWindow("")).toBe(false);
  expect(isVideoWindow("?view=main")).toBe(false);
});
