import { act, renderHook, waitFor } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { MemoryBackend } from "../backend/memory";
import { DEFAULT_VIDEO_SETTINGS, type ProjectDocument, type Track } from "../backend/port";
import { useDocument } from "../document/store";
import { useSession } from "../project/session";
import { cueOf, songProject } from "../test/cues";
import { createMockTransport } from "../transport/mock";
import {
  buildFeed,
  toggleVideoWindow,
  useVideoWindow,
  useVideoWindowFeed,
  windowSlot,
} from "./feed";
import type { VideoFeed, VideoWindowControl } from "./windowBridge";

function withVideo(doc: ProjectDocument, slot: "aux1" | "aux2", path: string): ProjectDocument {
  const [first, ...rest] = doc.tracks;
  if (!first) return doc;
  const media = { relativePath: null, absolutePath: path, offsetSeconds: 2.5, hidden: false };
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
  useVideoWindow.setState({ open: false });
});

test("a hidden Video 1 shows Video 2", () => {
  const doc = withVideo(withVideo(songProject(), "aux1", "/v/a.mp4"), "aux2", "/v/b.mp4");
  const track = doc.tracks[0] as Track;
  expect(windowSlot(track)).toBe("aux1");
  const aux1 = track.media.aux1;
  if (!aux1) throw new Error("no Video 1");
  const hidden = { ...track, media: { ...track.media, aux1: { ...aux1, hidden: true } } };
  expect(windowSlot(hidden)).toBe("aux2");
  expect(windowSlot(undefined)).toBeNull();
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
  const feed = buildFeed({
    track: doc.tracks[0],
    cues: doc.cues,
    cueTypes: doc.cueTypes,
    url: "http://127.0.0.1:4100/t/x/aux1?v=1",
    name: "a.mp4",
    missing: false,
    trackSeconds: 60,
    video: DEFAULT_VIDEO_SETTINGS,
    language: "en",
  });
  expect(feed.video).toEqual({
    url: "http://127.0.0.1:4100/t/x/aux1?v=1",
    name: "a.mp4",
    offsetSeconds: 2.5,
    missing: false,
  });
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
  const doc = withVideo(songProject(2), "aux1", "/v/a.mp4");
  act(() => {
    useDocument.getState().reset(doc, true);
    useDocument.getState().selectTrack(doc.tracks[0]?.id ?? null);
    useSession.setState({ unverifiedPaths: [] });
  });
  const { control, sent } = fakeControl();
  const hook = renderHook(() => useVideoWindowFeed(control, backend, transport, "vi"));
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

  // A new cue is sent; the video is not served again for it.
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
