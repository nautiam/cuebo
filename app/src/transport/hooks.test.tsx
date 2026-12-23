import { act, renderHook, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { expect, test } from "vitest";
import { MemoryAudio, MemoryBackend } from "../backend/memory";
import {
  type AudioPort,
  DEFAULT_SETTINGS,
  type EndOfTrack,
  type EngineStatus,
  type EngineTrack,
  type Track,
} from "../backend/port";
import { useDocument } from "../document/store";
import { useSession } from "../project/session";
import { boot, ServicesProvider } from "../services";
import { updateSection, useSettings } from "../settings/store";
import { sampleProject } from "../test/app";
import { createEngineTransport } from "./engine";
import { initEngineStatus, useEngineStatus } from "./engineStatus";
import { useSelectedTrackTiming, useTransportSync } from "./hooks";
import { createTransport } from "./index";
import { createMockTransport } from "./mock";
import type { LoadedTrack, Transport, TransportState } from "./port";

async function selected(paths: (string | null)[], missing: string[] = []) {
  const backend = new MemoryBackend();
  await boot(backend, "en");
  const doc = sampleProject(paths);
  const [track] = doc.tracks;
  if (track) Object.assign(track, { frameRate: "25", offsetFrames: 90000 });
  act(() => {
    useDocument.getState().reset(doc, true);
    useDocument.getState().selectTrack(track?.id ?? null);
    useSession.setState({ unverifiedPaths: missing });
  });
  return renderHook(() => useSelectedTrackTiming());
}

test("the loaded track carries its media path, frame rate and offset", async () => {
  const { result } = await selected(["/music/song.wav"]);
  await waitFor(() => expect(result.current?.frames).toBeGreaterThan(0));
  expect(result.current).toMatchObject({
    mediaPath: "/music/song.wav",
    frameRate: "25",
    offsetFrames: 90000,
  });
});

test("the loaded track carries the channels the file keeps LTC on", async () => {
  const backend = new MemoryBackend();
  await boot(backend, "en");
  const doc = sampleProject(["/music/song.wav"]);
  const [track] = doc.tracks;
  if (track) track.ltcChannels = [1];
  act(() => {
    useDocument.getState().reset(doc, true);
    useDocument.getState().selectTrack(track?.id ?? null);
  });
  const { result } = renderHook(() => useSelectedTrackTiming());
  await waitFor(() => expect(result.current?.frames).toBeGreaterThan(0));
  expect(result.current?.ltcChannels).toEqual([1]);
});

test("a track whose file is missing or not read yet has no media path", async () => {
  const { result } = await selected(["/music/gone.wav"], ["/music/gone.wav"]);
  expect(result.current).toMatchObject({ frames: 0, mediaPath: null, frameRate: "25" });
  const none = await selected([null]);
  expect(none.result.current).toMatchObject({ frames: 0, mediaPath: null });
});

test("changing only the offset reloads the track for the engine but keeps the playhead", async () => {
  const transport = createMockTransport(() => 0);
  const services = await boot(new MemoryBackend(), "en", transport);
  const doc = sampleProject(["/music/song.wav"]);
  const track = doc.tracks[0];
  if (!track) throw new Error("no track");
  act(() => {
    useDocument.getState().reset(doc, true);
    useDocument.getState().selectTrack(track.id);
  });
  const loads: (string | null)[] = [];
  const load = transport.load;
  transport.load = (next) => {
    loads.push(next ? `${next.id}:${next.offsetFrames}` : null);
    load(next);
  };
  const wrapper = ({ children }: { children: ReactNode }) => (
    <ServicesProvider value={services}>{children}</ServicesProvider>
  );
  renderHook(() => useTransportSync(), { wrapper });
  await waitFor(() => expect(transport.getState().sampleRate).toBe(48000));
  await waitFor(() => expect(loads.at(-1)).toBe(`${track.id}:0`));
  act(() => transport.seek(48000));
  act(() =>
    useDocument.getState().setTrackTiming(track.id, {
      frameRate: track.frameRate,
      offsetFrames: 1800,
      preRollSeconds: track.preRollSeconds,
    }),
  );
  expect(loads.at(-1)).toBe(`${track.id}:1800`);
  expect(transport.getState().positionSamples).toBe(48000);
});

async function syncedTrack() {
  let clock = 0;
  const transport = createMockTransport(() => clock);
  const services = await boot(new MemoryBackend(), "en", transport);
  const doc = sampleProject(["/music/song.wav"]);
  const track = doc.tracks[0];
  if (!track) throw new Error("no track");
  act(() => {
    useDocument.getState().reset(doc, true);
    useDocument.getState().selectTrack(track.id);
  });
  const wrapper = ({ children }: { children: ReactNode }) => (
    <ServicesProvider value={services}>{children}</ServicesProvider>
  );
  renderHook(() => useTransportSync(), { wrapper });
  // Playing needs the audio's length, which comes once the file is read.
  await waitFor(() => {
    act(() => transport.play());
    expect(transport.getState().status).toBe("playing");
  });
  act(() => transport.seek(48000));
  clock = 500;
  act(() => transport.tick());
  const offset = (offsetFrames: number) =>
    act(() =>
      useDocument.getState().setTrackTiming(track.id, {
        frameRate: track.frameRate,
        offsetFrames,
        preRollSeconds: track.preRollSeconds,
      }),
    );
  return { transport, offset, track };
}

test("changing only the offset while playing keeps playing from the same place", async () => {
  const { transport, offset } = await syncedTrack();
  expect(transport.getState().positionSamples).toBe(48000 + 24000);
  offset(1800);
  expect(transport.getState().status).toBe("playing");
  expect(transport.getState().positionSamples).toBe(72000);
});

test("a new offset for the playing track is only a load: the engine keeps its music going", async () => {
  const { transport, offset } = await syncedTrack();
  const calls: string[] = [];
  const { load, seek, play } = transport;
  transport.load = (...args) => {
    calls.push("load");
    load(...args);
  };
  transport.seek = (...args) => {
    calls.push("seek");
    seek(...args);
  };
  transport.play = () => {
    calls.push("play");
    play();
  };
  offset(1800);
  expect(calls).toEqual(["load"]);
});

test("a new aux file for the playing track loads it again and plays on from the same place", async () => {
  const { transport, track } = await syncedTrack();
  act(() => useDocument.getState().setVideoSlot(track.id, "aux1", "/music/song.wav"));
  expect(transport.getState()).toMatchObject({ status: "playing", positionSamples: 72000 });
});

test("changing only the offset while paused stays paused", async () => {
  const { transport, offset } = await syncedTrack();
  act(() => transport.pause());
  expect(transport.getState()).toMatchObject({ status: "paused", positionSamples: 72000 });
  offset(1800);
  expect(transport.getState().status).not.toBe("playing");
  expect(transport.getState().positionSamples).toBe(72000);
});

// Three tracks of 60 s at 48 kHz (the memory backend's audio), the transport's calls recorded.
async function threeTracks(endOfTrack: EndOfTrack = "playNext") {
  let clock = 0;
  const transport = createMockTransport(() => clock);
  const backend = new MemoryBackend();
  await backend.saveSettings({
    ...DEFAULT_SETTINGS,
    tracks: { ...DEFAULT_SETTINGS.tracks, endOfTrack },
  });
  const services = await boot(backend, "en", transport);
  const doc = sampleProject(["/music/a.wav", "/music/b.wav", "/music/c.wav"]);
  const [a, b, c] = doc.tracks as [Track, Track, Track];
  act(() => {
    useDocument.getState().reset(doc, true);
    useDocument.getState().selectTrack(a.id);
  });
  const nexts: [string | null, EndOfTrack, number | null][] = [];
  const loads: (string | null)[] = [];
  const { setNext, load } = transport;
  transport.setNext = (next, action) => {
    nexts.push([next?.id ?? null, action, next?.offsetFrames ?? null]);
    setNext(next, action);
  };
  transport.load = (next, promise, resume) => {
    loads.push(next?.id ?? null);
    load(next, promise, resume);
  };
  const wrapper = ({ children }: { children: ReactNode }) => (
    <ServicesProvider value={services}>{children}</ServicesProvider>
  );
  renderHook(() => useTransportSync(), { wrapper });
  const tick = (ms: number) => {
    clock += ms;
    act(() => transport.tick());
  };
  return { transport, nexts, loads, tick, a, b, c };
}

test("tells the transport the next track and the end action", async () => {
  const { nexts, b } = await threeTracks("playNext");
  await waitFor(() => expect(nexts.at(-1)).toEqual([b.id, "playNext", 0]));
  // Until the next track's audio was read it had no length, so none was sent.
  expect(nexts[0]?.[0]).toBeNull();
});

test("sends no next track for the last track", async () => {
  const { nexts, b, c } = await threeTracks("advance");
  await waitFor(() => expect(nexts.at(-1)?.[0]).toBe(b.id));
  act(() => useDocument.getState().selectTrack(c.id));
  await waitFor(() => expect(nexts.at(-1)).toEqual([null, "advance", null]));
});

test("sends the next track again when its timing changes", async () => {
  const { nexts, b } = await threeTracks("playNext");
  await waitFor(() => expect(nexts.at(-1)).toEqual([b.id, "playNext", 0]));
  act(() =>
    useDocument.getState().setTrackTiming(b.id, {
      frameRate: b.frameRate,
      offsetFrames: 1800,
      preRollSeconds: b.preRollSeconds,
    }),
  );
  expect(nexts.at(-1)).toEqual([b.id, "playNext", 1800]);
  // Moving the next track away changes which track comes next.
  act(() => useDocument.getState().moveTrack(b.id, 2));
  await waitFor(() => expect(nexts.at(-1)?.[0]).not.toBe(b.id));
});

test("a new mix on the next track is promised again, and nothing is loaded", async () => {
  const { transport, nexts, loads, b } = await threeTracks("playNext");
  await waitFor(() => expect(nexts.at(-1)).toEqual([b.id, "playNext", 0]));
  const promised: LoadedTrack[] = [];
  const { setNext } = transport;
  transport.setNext = (next, action) => {
    if (next) promised.push(next);
    setNext(next, action);
  };
  const loadCount = loads.length;
  act(() => useDocument.getState().setSlotGain(b.id, "main", -6));
  expect(promised.at(-1)?.mainGainDb).toBe(-6);
  expect(loads).toHaveLength(loadCount);
});

test("sends the end action again when the setting changes", async () => {
  const { nexts, a, b } = await threeTracks("stop");
  await waitFor(() => expect(nexts.at(-1)).toEqual([b.id, "stop", 0]));
  await act(() => updateSection("tracks", { endOfTrack: "advance" }));
  expect(nexts.at(-1)).toEqual([b.id, "advance", 0]);
  // The playing track's own choice wins.
  act(() => useDocument.getState().setTrackEndOfTrack(a.id, "playNext"));
  expect(nexts.at(-1)).toEqual([b.id, "playNext", 0]);
});

test("a new end action or next track is promised without loading the track again", async () => {
  const { nexts, loads, a, b, c } = await threeTracks("playNext");
  await waitFor(() => expect(nexts.at(-1)).toEqual([b.id, "playNext", 0]));
  const loadCount = loads.length;
  await act(() => updateSection("tracks", { endOfTrack: "advance" }));
  expect(nexts.at(-1)).toEqual([b.id, "advance", 0]);
  act(() => useDocument.getState().moveTrack(c.id, 1));
  await waitFor(() => expect(nexts.at(-1)?.[0]).toBe(c.id));
  expect(loads).toHaveLength(loadCount);
  expect(loads.at(-1)).toBe(a.id);
});

test("selects the track the transport moved on to without loading it again", async () => {
  const { transport, nexts, loads, tick, b, c } = await threeTracks("playNext");
  await waitFor(() => expect(nexts.at(-1)?.[0]).toBe(b.id));
  act(() => transport.seek(2_880_000 - 4800));
  act(() => transport.play());
  const loadsBefore = loads.length;
  tick(200);
  expect(transport.getState()).toMatchObject({ trackId: b.id, status: "playing" });
  expect(useDocument.getState().selectedTrackId).toBe(b.id);
  expect(loads).toHaveLength(loadsBefore);
  // Still playing from the start of the next track, and the one after it is promised.
  expect(transport.getState().positionSamples).toBe(0);
  await waitFor(() => expect(nexts.at(-1)?.[0]).toBe(c.id));
  tick(100);
  expect(transport.getState().positionSamples).toBe(4800);
});

const STATUS: EngineStatus = {
  device: { name: "Speakers", channels: 2, sampleRate: 48000 },
  problem: null,
  mtc: { state: "off", message: null },
  artnet: { state: "off", message: null },
  virtualMidi: true,
  timecodeIn: { state: "off", rate: null, timecode: null, problem: null, otherTrackId: null },
};

function statusAudio() {
  let handler: ((status: EngineStatus) => void) | null = null;
  const stopped = { count: 0 };
  const audio = {
    status: async () => STATUS,
    onStatus(next: (status: EngineStatus) => void) {
      handler = next;
      return () => {
        stopped.count += 1;
        handler = null;
      };
    },
  } as unknown as AudioPort;
  return { audio, emit: (status: EngineStatus) => handler?.(status), stopped };
}

test("engine status is read once and then follows the engine's events", async () => {
  const { audio, emit, stopped } = statusAudio();
  const stop = initEngineStatus(audio);
  await waitFor(() => expect(useEngineStatus.getState().status).toEqual(STATUS));
  const lost = { ...STATUS, device: null };
  emit(lost);
  expect(useEngineStatus.getState().status).toEqual(lost);
  stop();
  expect(stopped.count).toBe(1);
  const off = initEngineStatus(null);
  expect(useEngineStatus.getState().status).toBeNull();
  off();
});

test("createTransport uses the engine when the backend has one", () => {
  const plain = createTransport(new MemoryBackend(), () => 0);
  expect(plain.getState().engine).toBe("mock");
  const { audio } = statusAudio();
  const withEngine = Object.assign(new MemoryBackend(), {
    audio: { ...audio, onTransport: () => () => {} },
  });
  useEngineStatus.setState({ status: null });
  expect(createTransport(withEngine, () => 0).getState().engine).toBe("none");
});

test("the list follows the engine to an earlier promised track", async () => {
  // A transport the test moves by hand, as the engine does when it changes track by itself.
  let state: TransportState = {
    status: "playing",
    trackId: null,
    positionSamples: 0,
    sampleRate: 48000,
    engine: "audio",
    driver: "app",
  };
  const listeners = new Set<(state: TransportState) => void>();
  const promises: (string | null)[] = [];
  const transport: Transport = {
    getState: () => state,
    subscribe(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    load(next: LoadedTrack | null) {
      state = { ...state, trackId: next?.id ?? null };
      for (const listener of [...listeners]) listener(state);
    },
    play() {},
    pause() {},
    seek() {},
    setReturnToStart() {},
    setNext: (next) => promises.push(next?.id ?? null),
    stopChasing() {},
  };
  const backend = new MemoryBackend();
  await backend.saveSettings({
    ...DEFAULT_SETTINGS,
    tracks: { ...DEFAULT_SETTINGS.tracks, endOfTrack: "playNext" },
  });
  const services = await boot(backend, "en", transport);
  const doc = sampleProject(["/music/a.wav", "/music/b.wav", "/music/c.wav"]);
  const [a, b, c] = doc.tracks as [Track, Track, Track];
  act(() => {
    useDocument.getState().reset(doc, true);
    useDocument.getState().selectTrack(a.id);
  });
  renderHook(() => useTransportSync(), {
    wrapper: ({ children }: { children: ReactNode }) => (
      <ServicesProvider value={services}>{children}</ServicesProvider>
    ),
  });
  await waitFor(() => expect(promises.at(-1)).toBe(b.id));
  // The next track becomes C, and the engine moves to B before it hears about that.
  act(() => useDocument.getState().moveTrack(c.id, 1));
  await waitFor(() => expect(promises.at(-1)).toBe(c.id));
  act(() => {
    state = { ...state, trackId: b.id };
    for (const listener of [...listeners]) listener(state);
  });
  expect(useDocument.getState().selectedTrackId).toBe(b.id);
});

/** A transport the test moves by hand, as the engine does when it changes track by itself. */
async function handTransport() {
  let state: TransportState = {
    status: "playing",
    trackId: null,
    positionSamples: 0,
    sampleRate: 48000,
    engine: "audio",
    driver: "app",
  };
  const listeners = new Set<(state: TransportState) => void>();
  const promises: (string | null)[] = [];
  const loads: (string | null)[] = [];
  const seeks: number[] = [];
  const calls: string[] = [];
  const carried: (string | null | undefined)[] = [];
  const emit = (patch: Partial<TransportState>) => {
    state = { ...state, ...patch };
    for (const listener of [...listeners]) listener(state);
  };
  const transport: Transport = {
    getState: () => state,
    subscribe(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    load(next: LoadedTrack | null, promise?: { next: LoadedTrack | null }) {
      loads.push(next?.id ?? null);
      carried.push(promise ? (promise.next?.id ?? null) : undefined);
      calls.push(`load:${next?.id ?? null}`);
      emit({ trackId: next?.id ?? null, status: "stopped", positionSamples: 0 });
    },
    play() {},
    pause() {},
    seek(position) {
      seeks.push(position);
      emit({ positionSamples: position });
    },
    setReturnToStart() {},
    setNext(next) {
      promises.push(next?.id ?? null);
      calls.push(`next:${next?.id ?? null}`);
    },
    stopChasing() {},
  };
  const backend = new MemoryBackend();
  await backend.saveSettings({
    ...DEFAULT_SETTINGS,
    tracks: { ...DEFAULT_SETTINGS.tracks, endOfTrack: "playNext" },
  });
  const services = await boot(backend, "en", transport);
  const doc = sampleProject(["/music/a.wav", "/music/b.wav", "/music/c.wav"]);
  const [a, b, c] = doc.tracks as [Track, Track, Track];
  act(() => {
    useDocument.getState().reset(doc, true);
    useDocument.getState().selectTrack(a.id);
  });
  renderHook(() => useTransportSync(), {
    wrapper: ({ children }: { children: ReactNode }) => (
      <ServicesProvider value={services}>{children}</ServicesProvider>
    ),
  });
  await waitFor(() => expect(promises.at(-1)).toBe(b.id));
  return { emit, calls, loads, carried, seeks, a, b, c };
}

test("the hook does not follow a track the user left", async () => {
  const { emit, loads, b, c } = await handTransport();
  act(() => useDocument.getState().selectTrack(c.id));
  await waitFor(() => expect(loads.at(-1)).toBe(c.id));
  // The engine moved on to B just before it heard of the new choice.
  act(() => emit({ trackId: b.id, status: "playing" }));
  expect(useDocument.getState().selectedTrackId).toBe(c.id);
});

test("deleting the next track at the switch stops cleanly at the end of the track before", async () => {
  const { emit, calls, loads, seeks, a, b, c } = await handTransport();
  await waitFor(() => expect(loads.at(-1)).toBe(a.id));
  const aFrames = 2_880_000;
  act(() => {
    useDocument.getState().removeTrack(b.id);
    emit({ trackId: b.id, status: "playing", positionSamples: 0 });
  });
  const ids = useDocument.getState().document.tracks.map((track) => track.id);
  expect(useDocument.getState().selectedTrackId).toBe(a.id);
  expect(ids).not.toContain(b.id);
  expect(loads.at(-1)).toBe(a.id);
  expect(seeks.at(-1)).toBe(aFrames);
  // A load forgets the next track, so the new one is promised again after it.
  await waitFor(() => expect(calls.at(-1)).toBe(`next:${c.id}`));
  expect(calls.lastIndexOf(`next:${c.id}`)).toBeGreaterThan(calls.lastIndexOf(`load:${a.id}`));
});

test("after the next track is deleted at the switch, it is never promised again", async () => {
  const { emit, calls, loads, a, b, c } = await handTransport();
  await waitFor(() => expect(loads.at(-1)).toBe(a.id));
  act(() => {
    useDocument.getState().removeTrack(b.id);
    emit({ trackId: b.id, status: "playing", positionSamples: 0 });
  });
  await waitFor(() => expect(calls.at(-1)).toBe(`next:${c.id}`));
  expect(calls.slice(calls.lastIndexOf(`load:${a.id}`))).not.toContain(`next:${b.id}`);
});

class AudioBackend extends MemoryBackend {
  override readonly audio = new MemoryAudio();
}

async function engineTracks() {
  const backend = new AudioBackend();
  await backend.saveSettings({
    ...DEFAULT_SETTINGS,
    tracks: { ...DEFAULT_SETTINGS.tracks, endOfTrack: "playNext" },
  });
  const services = await boot(
    backend,
    "en",
    createEngineTransport(backend.audio, () => 0),
  );
  const doc = sampleProject(["/music/a.wav", "/music/b.wav", "/music/c.wav"]);
  const [a, b, c] = doc.tracks as [Track, Track, Track];
  act(() => {
    useDocument.getState().reset(doc, true);
    useDocument.getState().selectTrack(a.id);
  });
  renderHook(() => useTransportSync(), {
    wrapper: ({ children }: { children: ReactNode }) => (
      <ServicesProvider value={services}>{children}</ServicesProvider>
    ),
  });
  const { sent } = backend.audio;
  const transportCommands = (from: number) =>
    sent.slice(from).filter(([name]) => ["load", "edit", "next"].includes(name));
  // B's audio is read once A's next track is told, by a load or a next command.
  const promisesB = ([name, ...args]: [string, ...unknown[]]) =>
    name === "next"
      ? (args[0] as Track | null)?.id === b.id
      : (args[2] as { next: Track | null } | undefined)?.next?.id === b.id;
  await waitFor(() => expect(sent.some(promisesB)).toBe(true));
  return { services, backend, sent, transportCommands, a, b, c };
}

test.each([
  ["another LTC channel", (id: string) => useDocument.getState().setTrackLtcChannels(id, [1])],
  ["another Media 2", (id: string) => useDocument.getState().setVideoSlot(id, "aux1", "/m/x.wav")],
  ["another music file", (id: string) => useDocument.getState().setTrackMedia(id, "/music/d.wav")],
])("%s while chasing loads the track again and leaves the chase on", async (_, change) => {
  const { services, backend, sent, a } = await engineTracks();
  await updateSection("timecodeIn", { mode: "chase" });
  act(() =>
    backend.audio.emitTransport({
      trackId: a.id,
      status: "playing",
      positionSamples: 48000,
      driver: "chase",
    }),
  );
  const from = sent.length;
  const loads = () => sent.slice(from).filter(([name]) => name === "edit");
  const frames = () => (loads().at(-1)?.[2] as EngineTrack | undefined)?.frames;
  act(() => change(a.id));
  await waitFor(() => expect(frames()).toBeGreaterThan(0));
  // Undone, the file has been read already: the track loads again with the same length at once.
  const before = loads().length;
  act(() => useDocument.getState().undo());
  await waitFor(() => expect(loads().length).toBeGreaterThan(before));
  await waitFor(() => expect(frames()).toBeGreaterThan(0));
  const moves = sent.slice(from).map(([name]) => name);
  expect(moves.filter((name) => ["seek", "play", "stopChasing"].includes(name))).toEqual([]);
  expect(useSettings.getState().settings.timecodeIn.mode).toBe("chase");
  expect(services.transport.getState().driver).toBe("chase");
});

test("a new offset sent as the engine moves on leaves the page on the next track, playing", async () => {
  const { services, sent, transportCommands, a, b, c } = await engineTracks();
  const audio = services.backend.audio as MemoryAudio;
  act(() => services.transport.play());
  const from = sent.length;
  act(() =>
    useDocument.getState().setTrackTiming(a.id, {
      frameRate: a.frameRate,
      offsetFrames: 1800,
      preRollSeconds: a.preRollSeconds,
    }),
  );
  await waitFor(() => expect(transportCommands(from).length).toBeGreaterThan(0));
  const [name, seq] = transportCommands(from)[0] as [string, number];
  expect(name).toBe("edit");
  // The engine was on B already: it answers the edit from there.
  act(() => audio.emitTransport({ seq, trackId: b.id, status: "playing", positionSamples: 4800 }));
  expect(services.transport.getState()).toMatchObject({ trackId: b.id, status: "playing" });
  expect(useDocument.getState().selectedTrackId).toBe(b.id);
  await waitFor(() =>
    expect(sent.at(-1)).toEqual(["next", expect.objectContaining({ id: c.id }), "playNext"]),
  );
  expect(transportCommands(from).filter(([command]) => command === "load")).toEqual([]);
});

test.each([true, false])(
  "another track while chasing leaves the chase on, start of track %s",
  async (skip) => {
    const { services, backend, sent, a, c } = await engineTracks();
    await updateSection("tracks", { skipToStartOnChange: skip });
    await updateSection("timecodeIn", { mode: "chase" });
    act(() =>
      backend.audio.emitTransport({
        trackId: a.id,
        status: "playing",
        positionSamples: 48000,
        driver: "chase",
      }),
    );
    const from = sent.length;
    act(() => useDocument.getState().selectTrack(c.id));
    const read = ([name, , track]: [string, ...unknown[]]) =>
      (name === "load" || name === "edit") &&
      (track as EngineTrack).id === c.id &&
      (track as EngineTrack).frames > 0;
    await waitFor(() => expect(sent.slice(from).some(read)).toBe(true));
    const names = sent.slice(from).map(([name]) => name);
    expect(names.filter((name) => ["seek", "play", "stopChasing"].includes(name))).toEqual([]);
    expect(useSettings.getState().settings.timecodeIn.mode).toBe("chase");
    expect(services.transport.getState().driver).toBe("chase");
  },
);

test.each([
  [
    "a new offset and pre-roll",
    (track: Track) =>
      useDocument.getState().setTrackTiming(track.id, {
        frameRate: track.frameRate,
        offsetFrames: 1800,
        preRollSeconds: 2,
      }),
  ],
  [
    "another LTC channel",
    (track: Track) => useDocument.getState().setTrackLtcChannels(track.id, [1]),
  ],
  [
    "another Media 2",
    (track: Track) => useDocument.getState().setVideoSlot(track.id, "aux1", "/m/x.wav"),
  ],
  [
    "another music file",
    (track: Track) => useDocument.getState().setTrackMedia(track.id, "/music/d.wav"),
  ],
])("%s sent as the engine moves on does not bring the track back", async (_, change) => {
  const { services, backend, sent, transportCommands, a, b } = await engineTracks();
  act(() => services.transport.play());
  const from = sent.length;
  act(() => change(a));
  await waitFor(() => expect(transportCommands(from).length).toBeGreaterThan(0));
  const seq = transportCommands(from).findLast(([name]) => name === "edit")?.[1] as number;
  act(() =>
    backend.audio.emitTransport({ seq, trackId: b.id, status: "playing", positionSamples: 4800 }),
  );
  expect(services.transport.getState()).toMatchObject({ trackId: b.id, status: "playing" });
  expect(useDocument.getState().selectedTrackId).toBe(b.id);
  const names = sent.slice(from).map(([name]) => name);
  expect(names.filter((name) => ["load", "seek", "play"].includes(name))).toEqual([]);
});

test("a load carries the next track already read, with no next command after it", async () => {
  const { services, sent, transportCommands, a, b, c } = await engineTracks();
  act(() => useDocument.getState().selectTrack(c.id));
  await waitFor(() => expect(services.transport.getState().trackId).toBe(c.id));
  const from = sent.length;
  act(() => useDocument.getState().selectTrack(a.id));
  await waitFor(() => expect(services.transport.getState().trackId).toBe(a.id));
  await waitFor(() => expect(transportCommands(from).length).toBeGreaterThan(0));
  expect(transportCommands(from)).toEqual([
    [
      "load",
      expect.any(Number),
      expect.objectContaining({ id: a.id }),
      { next: expect.objectContaining({ id: b.id }), endAction: "playNext" },
    ],
  ]);
});

test("the last track's load is followed by a next command with no track", async () => {
  const { services, sent, transportCommands, a, c } = await engineTracks();
  // C's audio read first, so the load below is the only one.
  const readC = ([name, , track]: [string, ...unknown[]]) =>
    (name === "load" || name === "edit") &&
    (track as { id: string; frames: number } | null)?.id === c.id &&
    (track as { frames: number }).frames > 0;
  act(() => useDocument.getState().selectTrack(c.id));
  await waitFor(() => expect(sent.some(readC)).toBe(true));
  act(() => useDocument.getState().selectTrack(a.id));
  await waitFor(() => expect(services.transport.getState().trackId).toBe(a.id));
  const from = sent.length;
  act(() => useDocument.getState().selectTrack(c.id));
  await waitFor(() => expect(services.transport.getState().trackId).toBe(c.id));
  await waitFor(() => expect(transportCommands(from).length).toBeGreaterThan(1));
  expect(transportCommands(from)).toEqual([
    [
      "load",
      expect.any(Number),
      expect.objectContaining({ id: c.id }),
      { next: null, endAction: "playNext" },
    ],
    ["next", null, "playNext"],
  ]);
});

test("at a switch to a deleted track, the load back carries the promise still standing", async () => {
  const { emit, calls, loads, carried, a, b, c } = await handTransport();
  await waitFor(() => expect(loads.at(-1)).toBe(a.id));
  // The next track becomes C, and the engine moves to B, deleted, before it hears about that.
  act(() => useDocument.getState().moveTrack(c.id, 1));
  await waitFor(() => expect(calls.at(-1)).toBe(`next:${c.id}`));
  act(() => {
    useDocument.getState().removeTrack(b.id);
    emit({ trackId: b.id, status: "playing", positionSamples: 0 });
  });
  expect(loads.at(-1)).toBe(a.id);
  expect(carried.at(-1)).toBe(c.id);
});

test("at a switch to a deleted next track, the load back carries no promise of it", async () => {
  const { emit, loads, carried, a, b } = await handTransport();
  await waitFor(() => expect(loads.at(-1)).toBe(a.id));
  act(() => {
    useDocument.getState().removeTrack(b.id);
    emit({ trackId: b.id, status: "playing", positionSamples: 0 });
  });
  expect(loads.at(-1)).toBe(a.id);
  expect(carried.at(-1)).toBeUndefined();
});

test("a new offset sends only an edit: the engine keeps its next track", async () => {
  const { sent, transportCommands, a } = await engineTracks();
  const from = sent.length;
  act(() =>
    useDocument.getState().setTrackTiming(a.id, {
      frameRate: a.frameRate,
      offsetFrames: 1800,
      preRollSeconds: a.preRollSeconds,
    }),
  );
  await waitFor(() => expect(transportCommands(from).length).toBeGreaterThan(0));
  expect(transportCommands(from)).toEqual([
    [
      "edit",
      expect.any(Number),
      expect.objectContaining({ id: a.id, offsetFrames: 1800 }),
      undefined,
      undefined,
    ],
  ]);
});
