import { act, renderHook, waitFor } from "@testing-library/react";
import { createElement, type ReactNode } from "react";
import { afterEach, expect, test, vi } from "vitest";
import { MemoryBackend } from "../backend/memory";
import { DEFAULT_VIDEO_SETTINGS, type ProjectDocument } from "../backend/port";
import { useDocument } from "../document/store";
import { useSession } from "../project/session";
import { boot, ServicesProvider } from "../services";
import { cueOf, songProject } from "../test/cues";
import { createMockTransport } from "../transport/mock";
import {
  buildFeed,
  FEED_LIMITS,
  fitFeed,
  toggleVideoWindow,
  useVideoWindow,
  useVideoWindowFeed,
} from "./feed";
import { clearVideoSources, useVideoServing } from "./sources";
import type { VideoFeed, VideoWindowControl } from "./windowBridge";

function withVideo(doc: ProjectDocument, slot: "aux1" | "aux2", path: string): ProjectDocument {
  const [first, ...rest] = doc.tracks;
  if (!first) return doc;
  const media = {
    relativePath: null,
    absolutePath: path,
    offsetSeconds: 2.5,
    hidden: false,
    gainDb: 0,
    muted: false,
  };
  return { ...doc, tracks: [{ ...first, media: { ...first.media, [slot]: media } }, ...rest] };
}

function fakeControl() {
  let onWindow: ((open: boolean) => void) | null = null;
  const sent: VideoFeed[] = [];
  const control: VideoWindowControl = {
    open: vi.fn(async () => onWindow?.(true)),
    close: vi.fn(async () => onWindow?.(false)),
    monitors: vi.fn(async () => []),
    sendFeed: vi.fn(async (feed: VideoFeed) => {
      sent.push(feed);
    }),
    onWindow: (handler) => {
      onWindow = handler;
      return () => {
        onWindow = null;
      };
    },
  };
  return { control, sent };
}

afterEach(() => {
  vi.useRealTimers();
  useVideoWindow.setState({ open: false });
  useSession.setState({ notice: null });
  clearVideoSources();
});

test("the feed carries only what the overlays need", () => {
  let doc = withVideo(songProject(), "aux1", "/secret/show/a.mp4");
  const cue = cueOf(doc, "c1", 25, 0, {
    label: "Go",
    number: "12",
    note: "Blackout",
    osc: "/secret/osc",
    command: "SECRET-COMMAND",
  });
  doc = { ...doc, cues: [cue] };
  const input = {
    track: doc.tracks[0],
    slot: "aux1" as const,
    cues: doc.cues,
    cueTypes: doc.cueTypes,
    source: {
      path: "/secret/show/a.mp4",
      status: "ready" as const,
      url: "http://127.0.0.1:4100/t/x/aux1?v=1",
    },
    name: "a.mp4",
    missing: false,
    trackSeconds: 60,
    video: DEFAULT_VIDEO_SETTINGS,
    language: "en",
  };
  const feed = buildFeed(input);
  expect(feed.video).toEqual({
    url: "http://127.0.0.1:4100/t/x/aux1?v=1",
    name: "a.mp4",
    offsetSeconds: 2.5,
    missing: false,
    refused: false,
  });
  // Refused by the shell, or not yet answered.
  const refused = buildFeed({
    ...input,
    source: { path: "/secret/show/a.mp4", status: "refused" },
  });
  expect(refused.video).toMatchObject({ url: "", refused: true, missing: false });
  expect(
    buildFeed({ ...input, source: { path: "/secret/show/a.mp4", status: "serving" } }).video,
  ).toBeNull();
  expect(Object.keys(feed.cues[0] ?? {}).sort()).toEqual(
    ["frame", "id", "label", "note", "number", "typeId"].sort(),
  );
  expect(Object.keys(feed.cueTypes[0] ?? {}).sort()).toEqual(["color", "id"]);
  const text = JSON.stringify(feed);
  for (const kept of ["/secret/show", "/secret/osc", "SECRET-COMMAND"]) {
    expect(text).not.toContain(kept);
  }
});

test("the open video window is told what the loaded track shows", async () => {
  const backend = new MemoryBackend();
  const transport = createMockTransport(() => 0);
  const services = await boot(backend, "en", transport);
  const doc = withVideo(songProject(2), "aux1", "/v/a.mp4");
  act(() => {
    useDocument.getState().reset(doc, true);
    useDocument.getState().selectTrack(doc.tracks[0]?.id ?? null);
    useSession.setState({ unverifiedPaths: [] });
  });
  const { control, sent } = fakeControl();
  const wrapper = ({ children }: { children: ReactNode }) =>
    createElement(ServicesProvider, { value: services }, children);
  const hook = renderHook(
    () => {
      useVideoServing();
      useVideoWindowFeed(control, backend, transport, "vi");
    },
    { wrapper },
  );
  // Closed: nothing is sent.
  await new Promise((done) => setTimeout(done, 150));
  expect(sent).toHaveLength(0);

  await act(() => toggleVideoWindow(control));
  expect(useVideoWindow.getState().open).toBe(true);
  await waitFor(() => expect(sent).toHaveLength(1));
  const first = sent[0] as VideoFeed;
  expect(first.trackId).toBe(doc.tracks[0]?.id);
  expect(first.video?.url).toMatch(/^memory-media:\/\/localhost\/.+\/aux1\?v=1$/);
  expect(first.language).toBe("vi");

  // The address is the one the main window plays from; a new cue does not serve it again.
  expect(backend.servedVideo(doc.tracks[0]?.id ?? "", "aux1")).toBe("/v/a.mp4");
  const { id: trackId = "" } = doc.tracks[0] ?? {};
  const typeId = doc.cueTypes[0]?.id ?? "";
  act(() => void useDocument.getState().addCues([{ trackId, typeId, frame: 10, note: "Now" }]));
  await waitFor(() => expect(sent).toHaveLength(2));
  expect(sent[1]?.cues.map((cue) => cue.note)).toEqual(["Now"]);
  expect(sent[1]?.video?.url).toBe(first.video?.url);

  // A missing file has no address, and the window says so.
  act(() => useSession.setState({ unverifiedPaths: ["/v/a.mp4"] }));
  await waitFor(() => expect(sent).toHaveLength(3));
  expect(sent[2]?.video).toMatchObject({ url: "", missing: true });

  await act(() => toggleVideoWindow(control));
  expect(control.close).toHaveBeenCalled();
  act(() => useDocument.getState().selectTrack(doc.tracks[1]?.id ?? null));
  await new Promise((done) => setTimeout(done, 150));
  expect(sent).toHaveLength(3);
  hook.unmount();
});

test("without a shell there is no video window", async () => {
  await expect(toggleVideoWindow(null)).resolves.toBeUndefined();
});

function bigFeed(cues: number, text = "x"): VideoFeed {
  const feed = buildFeed({
    track: songProject().tracks[0],
    slot: null,
    cues: [],
    cueTypes: [],
    source: null,
    name: "",
    missing: false,
    trackSeconds: 60,
    video: DEFAULT_VIDEO_SETTINGS,
    language: "en",
  });
  const cue = { id: "c", frame: 0, typeId: "t", label: text, number: null, note: text };
  return { ...feed, cues: Array.from({ length: cues }, (_, i) => ({ ...cue, id: `c${i}` })) };
}

test("a feed over the shell's limits is cut down to them, and says so", () => {
  const small = bigFeed(3);
  expect(fitFeed(small)).toEqual({ feed: small, trimmed: false });
  const many = fitFeed(bigFeed(FEED_LIMITS.cues + 5));
  expect(many.trimmed).toBe(true);
  expect(many.feed.cues).toHaveLength(FEED_LIMITS.cues);
  // A text is cut on a whole character, within the bytes the shell takes.
  const long = fitFeed(bigFeed(1, "é".repeat(FEED_LIMITS.textBytes)));
  expect(long.trimmed).toBe(true);
  const label = long.feed.cues[0]?.label ?? "";
  expect(new TextEncoder().encode(label).length).toBeLessThanOrEqual(FEED_LIMITS.textBytes);
  expect(label).toBe("é".repeat(FEED_LIMITS.textBytes / 2));
});

test("a feed with nothing to cut comes back as it is, and only a cut cue is made again", () => {
  const small = bigFeed(3);
  expect(fitFeed(small).feed).toBe(small);
  const cues = small.cues.map((cue, i) =>
    i === 1 ? { ...cue, note: "x".repeat(FEED_LIMITS.textBytes + 1) } : cue,
  );
  const one = fitFeed({ ...small, cues });
  expect(one.trimmed).toBe(true);
  expect(one.feed.cues[0]).toBe(cues[0]);
  expect(one.feed.cues[1]).not.toBe(cues[1]);
  expect(one.feed.cues[1]?.note).toHaveLength(FEED_LIMITS.textBytes);
  expect(one.feed.cues[2]).toBe(cues[2]);
  expect(one.feed.cueTypes).toBe(small.cueTypes);
});

async function openFeed(control: VideoWindowControl, cues = 0) {
  const backend = new MemoryBackend();
  const transport = createMockTransport(() => 0);
  const services = await boot(backend, "en", transport);
  let doc = songProject();
  const trackId = doc.tracks[0]?.id ?? "";
  const typeId = doc.cueTypes[0]?.id ?? "";
  doc = {
    ...doc,
    cues: Array.from({ length: cues }, (_, i) => ({
      ...cueOf(doc, `c${i}`, i, 0),
      trackId,
      typeId,
    })),
  };
  act(() => {
    useDocument.getState().reset(doc, true);
    useDocument.getState().selectTrack(trackId);
    useSession.setState({ unverifiedPaths: [], notice: null });
  });
  const wrapper = ({ children }: { children: ReactNode }) =>
    createElement(ServicesProvider, { value: services }, children);
  const hook = renderHook(() => useVideoWindowFeed(control, backend, transport, "en"), {
    wrapper,
  });
  await act(() => toggleVideoWindow(control));
  return hook;
}

test("a track with more cues than the window takes still reaches it, with a notice", async () => {
  const { control, sent } = fakeControl();
  const hook = await openFeed(control, FEED_LIMITS.cues + 1);
  await waitFor(() => expect(sent).toHaveLength(1));
  expect(sent[0]?.cues).toHaveLength(FEED_LIMITS.cues);
  expect(useSession.getState().notice).toMatchObject({ kind: "info", key: "video.feedTrimmed" });
  hook.unmount();
});

test("a feed the shell would not take is sent again, and the failure is told once", async () => {
  // Clock time only: time spent opening must not bring the resend before the first check.
  vi.useFakeTimers();
  const error = vi.spyOn(console, "error").mockImplementation(() => {});
  const { control, sent } = fakeControl();
  let fail = true;
  control.sendFeed = vi.fn(async (feed: VideoFeed) => {
    if (fail) throw { code: "invalid", message: "no" };
    sent.push(feed);
  });
  const hook = await openFeed(control);
  await act(() => vi.advanceTimersByTimeAsync(150));
  expect(control.sendFeed).toHaveBeenCalledTimes(1);
  expect(useSession.getState().notice).toMatchObject({ kind: "info", key: "video.feedFailed" });
  await act(() => vi.advanceTimersByTimeAsync(2200));
  expect(vi.mocked(control.sendFeed).mock.calls.length).toBeGreaterThanOrEqual(2);
  expect(error).toHaveBeenCalledTimes(1);
  fail = false;
  await act(() => vi.advanceTimersByTimeAsync(1200));
  expect(sent).toHaveLength(1);
  hook.unmount();
});

test("a second press while the window is still opening does not open it twice", async () => {
  const { control } = fakeControl();
  let finish = () => {};
  control.open = vi.fn(
    () =>
      new Promise<void>((done) => {
        finish = done;
      }),
  );
  const first = toggleVideoWindow(control);
  const second = toggleVideoWindow(control);
  expect(control.open).toHaveBeenCalledTimes(1);
  finish();
  await Promise.all([first, second]);
});

test("a window that will not open is told, not swallowed", async () => {
  const error = vi.spyOn(console, "error").mockImplementation(() => {});
  const { control } = fakeControl();
  control.open = vi.fn(async () => {
    throw { code: "io", message: "no display" };
  });
  await expect(toggleVideoWindow(control)).resolves.toBeUndefined();
  expect(useSession.getState().notice).toEqual({
    kind: "info",
    key: "video.windowFailed",
    values: { message: "no display" },
  });
  expect(error).toHaveBeenCalled();
});
