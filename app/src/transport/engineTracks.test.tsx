import { act, screen, waitFor } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { MemoryAudio, MemoryBackend } from "../backend/memory";
import type { EngineTrack, MediaAnalysis } from "../backend/port";
import { useDocument } from "../document/store";
import { openApp, sampleProject } from "../test/app";

function analysis(sampleRate: number, seconds: number): MediaAnalysis {
  const buckets = Math.ceil((sampleRate * seconds) / 256);
  return {
    sampleRate,
    channels: 2,
    frames: sampleRate * seconds,
    framesPerBucket: 256,
    min: new Float32Array(buckets),
    max: new Float32Array(buckets),
    ltcHint: null,
  };
}

class ShowBackend extends MemoryBackend {
  override readonly audio: MemoryAudio = new MemoryAudio();
  /** Paths whose analysis waits until the test lets it go. */
  held = new Map<string, () => void>();
  hold(path: string): void {
    this.held.set(path, () => {});
  }
  release(path: string): void {
    this.held.get(path)?.();
    this.held.delete(path);
  }
  override async analyzeMedia(path: string, exclude: number[] = []): Promise<MediaAnalysis> {
    if (this.held.has(path)) {
      await new Promise<void>((resolve) => this.held.set(path, resolve));
    }
    return super.analyzeMedia(path, exclude);
  }
}

const SONGS = ["/music/a.wav", "/music/b.wav"];

function show(backend: ShowBackend) {
  backend.seedMedia(SONGS[0] ?? "", analysis(48000, 60));
  backend.seedMedia(SONGS[1] ?? "", analysis(44100, 30));
  // The middle track has no audio at all.
  const doc = sampleProject([SONGS[0] ?? "", null, SONGS[1] ?? ""]);
  const [first] = doc.tracks;
  if (first) first.preRollSeconds = 2;
  return doc;
}

const sentTracks = (backend: ShowBackend): EngineTrack[][] =>
  backend.audio.sent.flatMap((entry) => (entry[0] === "tracks" ? [entry[1] as EngineTrack[]] : []));

test("opening a project sends every track that has audio, as the load command would", async () => {
  const backend = new ShowBackend();
  const doc = show(backend);
  await openApp(doc, backend);
  await waitFor(() => expect(sentTracks(backend).at(-1)).toHaveLength(2));
  const [first, , third] = doc.tracks;
  expect(sentTracks(backend).at(-1)).toEqual([
    {
      id: first?.id,
      mediaPath: SONGS[0],
      sampleRate: 48000,
      frames: 48000 * 60,
      preRollSamples: 96000,
      frameRate: "30",
      offsetFrames: 0,
      ltcChannels: [],
    },
    {
      id: third?.id,
      mediaPath: SONGS[1],
      sampleRate: 44100,
      frames: 44100 * 30,
      preRollSamples: 0,
      frameRate: "30",
      offsetFrames: 0,
      ltcChannels: [],
    },
  ]);
});

test("no message is an empty list sent for nothing", async () => {
  const backend = new ShowBackend();
  const doc = show(backend);
  await openApp(doc, backend);
  await waitFor(() => expect(sentTracks(backend).length).toBeGreaterThan(0));
  expect(sentTracks(backend).every((tracks) => tracks.length > 0)).toBe(true);
});

test("changing a track's offset sends the list again, and so does undoing it", async () => {
  const backend = new ShowBackend();
  const doc = show(backend);
  await openApp(doc, backend);
  await waitFor(() => expect(sentTracks(backend).at(-1)).toHaveLength(2));
  const before = sentTracks(backend).length;
  const [first] = doc.tracks;
  act(() =>
    useDocument
      .getState()
      .setTrackTiming(first?.id ?? "", { frameRate: "30", offsetFrames: 900, preRollSeconds: 2 }),
  );
  await waitFor(() => expect(sentTracks(backend)).toHaveLength(before + 1));
  expect(sentTracks(backend).at(-1)?.[0]?.offsetFrames).toBe(900);
  act(() => useDocument.getState().undo());
  await waitFor(() => expect(sentTracks(backend)).toHaveLength(before + 2));
  expect(sentTracks(backend).at(-1)?.[0]?.offsetFrames).toBe(0);
});

test("nothing is sent when nothing the engine needs has changed", async () => {
  const backend = new ShowBackend();
  const doc = show(backend);
  await openApp(doc, backend);
  await waitFor(() => expect(sentTracks(backend).at(-1)).toHaveLength(2));
  const before = sentTracks(backend).length;
  const [first, , third] = doc.tracks;
  // Choosing another track, and a change that is not timing, leave the list as it is.
  act(() => useDocument.getState().selectTrack(third?.id ?? ""));
  act(() => useDocument.getState().selectTrack(first?.id ?? ""));
  act(() => useDocument.getState().setTrackColor(first?.id ?? "", "#FF8800"));
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 30));
  });
  expect(sentTracks(backend)).toHaveLength(before);
});

test("a track whose audio is not read yet is left out, and sent when it has been read", async () => {
  const backend = new ShowBackend();
  const doc = show(backend);
  backend.hold(SONGS[1] ?? "");
  await openApp(doc, backend);
  const [first, , third] = doc.tracks;
  await waitFor(() =>
    expect(
      sentTracks(backend)
        .at(-1)
        ?.map((track) => track.id),
    ).toEqual([first?.id]),
  );
  await act(async () => {
    backend.release(SONGS[1] ?? "");
  });
  await waitFor(() =>
    expect(
      sentTracks(backend)
        .at(-1)
        ?.map((track) => track.id),
    ).toEqual([first?.id, third?.id]),
  );
});

test("a failed send is only logged", async () => {
  const backend = new ShowBackend();
  backend.audio.setTracks = () => {
    throw new Error("no shell");
  };
  const spy = vi.spyOn(console, "error").mockImplementation(() => {});
  await openApp(show(backend), backend);
  await waitFor(() => expect(spy).toHaveBeenCalled());
  spy.mockRestore();
});

test("the notice for timecode that belongs to another track names that track", async () => {
  const backend = new ShowBackend();
  const doc = show(backend);
  await openApp(doc, backend);
  await waitFor(() => expect(sentTracks(backend).at(-1)).toHaveLength(2));
  const other = sentTracks(backend).at(-1)?.[1];
  const name = doc.tracks.find((track) => track.id === other?.id)?.name;
  act(() =>
    backend.audio.setTimecodeIn({
      state: "locked",
      problem: "otherTrack",
      otherTrackId: other?.id ?? null,
    }),
  );
  expect(name).toBeTruthy();
  expect((await screen.findByTestId("timecode-in-notice")).textContent).toBe(
    `Incoming timecode belongs to track ${name}`,
  );
});
