import { act, renderHook, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { expect, test } from "vitest";
import { MemoryBackend } from "../backend/memory";
import type { AudioPort, EngineStatus } from "../backend/port";
import { useDocument } from "../document/store";
import { useSession } from "../project/session";
import { boot, ServicesProvider } from "../services";
import { sampleProject } from "../test/app";
import { initEngineStatus, useEngineStatus } from "./engineStatus";
import { useSelectedTrackTiming, useTransportSync } from "./hooks";
import { createTransport } from "./index";
import { createMockTransport } from "./mock";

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
  return { transport, offset };
}

test("changing only the offset while playing keeps playing from the same place", async () => {
  const { transport, offset } = await syncedTrack();
  expect(transport.getState().positionSamples).toBe(48000 + 24000);
  offset(1800);
  expect(transport.getState().status).toBe("playing");
  expect(transport.getState().positionSamples).toBe(72000);
});

test("changing only the offset while paused stays paused", async () => {
  const { transport, offset } = await syncedTrack();
  act(() => transport.pause());
  expect(transport.getState()).toMatchObject({ status: "paused", positionSamples: 72000 });
  offset(1800);
  expect(transport.getState().status).not.toBe("playing");
  expect(transport.getState().positionSamples).toBe(72000);
});

const STATUS: EngineStatus = {
  device: { name: "Speakers", channels: 2, sampleRate: 48000 },
  problem: null,
  mtc: { state: "off", message: null },
  artnet: { state: "off", message: null },
  virtualMidi: true,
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
