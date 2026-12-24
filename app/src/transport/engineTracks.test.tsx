import { act, screen, waitFor } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { MemoryAudio, MemoryBackend } from "../backend/memory";
import type { EngineTrack, MediaAnalysis, SlotMix } from "../backend/port";
import { useDocument } from "../document/store";
import { openApp, sampleProject } from "../test/app";
import { useMixPreview } from "./engineTracks";
import { createTransport } from "./index";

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
      mainGainDb: 0,
      aux: [null, null],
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
      mainGainDb: 0,
      aux: [null, null],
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

test("the project opened again while it is open can be played, and the engine has every track", async () => {
  const backend = new ShowBackend();
  const { services } = await openApp(show(backend), backend);
  const play = () => screen.getByRole("button", { name: "Play" }) as HTMLButtonElement;
  await waitFor(() => expect(sentTracks(backend).at(-1)).toHaveLength(2));
  await waitFor(() => expect(play().disabled).toBe(false));
  const before = sentTracks(backend).length;
  await act(() => services.lifecycle.openProject("/shows/a.cuebo"));
  await waitFor(() => expect(play().disabled).toBe(false));
  expect(screen.queryByText("Reading audio…")).toBeNull();
  await waitFor(() => expect(sentTracks(backend).at(-1)).toHaveLength(2));
  expect(sentTracks(backend).length).toBeGreaterThan(before);
});

test("the project opened again is loaded without music before it is loaded with it", async () => {
  const backend = new ShowBackend();
  const doc = show(backend);
  const { services } = await openApp(
    doc,
    backend,
    createTransport(backend, () => 0),
  );
  const loads = () =>
    backend.audio.sent.flatMap(([name, , track]) =>
      name === "load" || name === "edit" ? [(track as EngineTrack | null)?.mediaPath ?? null] : [],
    );
  await waitFor(() => expect(loads().at(-1)).toBe(SONGS[0]));
  const before = loads().length;
  await act(() => services.lifecycle.openProject("/shows/a.cuebo"));
  await waitFor(() => expect(loads().at(-1)).toBe(SONGS[0]));
  // Without the first, the engine takes the second for an edit and keeps the music it has.
  expect(loads().slice(before)).toEqual([null, SONGS[0]]);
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

const sentMixes = (backend: ShowBackend): SlotMix[][] =>
  backend.audio.sent.flatMap((entry) => (entry[0] === "slotMix" ? [entry[1] as SlotMix[]] : []));

async function showWithAux(backend: ShowBackend) {
  const doc = show(backend);
  const [first] = doc.tracks;
  if (first) {
    first.media.aux1 = {
      relativePath: null,
      absolutePath: "/media/click.wav",
      offsetSeconds: 1.5,
      hidden: false,
      gainDb: 0,
      muted: true,
    };
  }
  const app = await openApp(doc, backend);
  await waitFor(() => expect(sentTracks(backend).at(-1)).toHaveLength(2));
  await waitFor(() => expect(sentMixes(backend)).toHaveLength(1));
  const load = vi.spyOn(app.services.transport, "load");
  return { id: first?.id ?? "", load };
}

test("the loaded track's mix goes to the engine, and its Media 2 goes with its track", async () => {
  const backend = new ShowBackend();
  const { id } = await showWithAux(backend);
  expect(backend.audio.sent.filter((entry) => entry[0] === "slotMix").at(-1)?.[2]).toBe(id);
  expect(sentTracks(backend).at(-1)?.[0]?.aux).toEqual([
    { path: "/media/click.wav", offsetSeconds: 1.5, gainDb: 0, muted: true },
    null,
  ]);
  expect(sentMixes(backend).at(-1)).toEqual([
    { offsetSeconds: 0, gainDb: 0, muted: false },
    { offsetSeconds: 1.5, gainDb: 0, muted: true },
    { offsetSeconds: 0, gainDb: 0, muted: false },
  ]);
});

test("a volume, mute or offset change is one mix message and no load; the list follows it", async () => {
  const backend = new ShowBackend();
  const { id, load } = await showWithAux(backend);
  const tracksBefore = sentTracks(backend).length;
  act(() => useDocument.getState().setSlotGain(id, "aux1", -12));
  await waitFor(() => expect(sentMixes(backend)).toHaveLength(2));
  expect(sentMixes(backend).at(-1)?.[1]).toEqual({ offsetSeconds: 1.5, gainDb: -12, muted: true });
  act(() => useDocument.getState().setSlotMuted(id, "aux1", false));
  act(() => useDocument.getState().setSlotGain(id, "main", -3));
  await waitFor(() => expect(sentMixes(backend)).toHaveLength(4));
  expect(sentMixes(backend).at(-1)?.slice(0, 2)).toEqual([
    { offsetSeconds: 0, gainDb: -3, muted: false },
    { offsetSeconds: 1.5, gainDb: -12, muted: false },
  ]);
  act(() => useDocument.getState().setVideoOffset(id, "aux1", 3));
  await waitFor(() => expect(sentMixes(backend)).toHaveLength(5));
  expect(sentMixes(backend).at(-1)?.[1]?.offsetSeconds).toBe(3);
  // A track the engine moves to by itself starts with the mix it was last told.
  await waitFor(() => expect(sentTracks(backend)).toHaveLength(tracksBefore + 4));
  expect(sentTracks(backend).at(-1)?.[0]).toMatchObject({
    mainGainDb: -3,
    aux: [{ path: "/media/click.wav", offsetSeconds: 3, gainDb: -12, muted: false }, null],
  });
  expect(load).not.toHaveBeenCalled();
});

test("a new file in Media 2 is a new track for the engine, and keeps the slot's mix", async () => {
  const backend = new ShowBackend();
  const { id, load } = await showWithAux(backend);
  const tracksBefore = sentTracks(backend).length;
  act(() => useDocument.getState().setVideoSlot(id, "aux1", "/media/other.mp3"));
  await waitFor(() => expect(sentTracks(backend)).toHaveLength(tracksBefore + 1));
  expect(sentTracks(backend).at(-1)?.[0]?.aux[0]).toEqual({
    path: "/media/other.mp3",
    offsetSeconds: 1.5,
    gainDb: 0,
    muted: true,
  });
  expect(load).toHaveBeenCalledTimes(1);
  expect(load.mock.calls[0]?.[0]?.aux[0]?.path).toBe("/media/other.mp3");
});

test("each track the transport loads gets its own mix, and a held slider is heard before it is let go", async () => {
  const backend = new ShowBackend();
  const { id } = await showWithAux(backend);
  const third = useDocument.getState().document.tracks[2]?.id ?? "";
  act(() => useDocument.getState().setSlotGain(third, "main", -9));
  act(() => useDocument.getState().selectTrack(third));
  await waitFor(() => expect(sentMixes(backend).at(-1)?.[0]?.gainDb).toBe(-9));
  expect(sentMixes(backend).at(-1)?.[1]).toEqual({ offsetSeconds: 0, gainDb: 0, muted: false });
  act(() => useDocument.getState().selectTrack(id));
  await waitFor(() => expect(sentMixes(backend).at(-1)?.[1]?.muted).toBe(true));
  const count = sentMixes(backend).length;
  act(() => useMixPreview.setState({ preview: { trackId: id, slot: "aux1", gainDb: -30 } }));
  await waitFor(() => expect(sentMixes(backend)).toHaveLength(count + 1));
  expect(sentMixes(backend).at(-1)?.[1]?.gainDb).toBe(-30);
  expect(useDocument.getState().document.tracks[0]?.media.aux1?.gainDb).toBe(0);
  act(() => useMixPreview.setState({ preview: null }));
});
