import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import {
  type AudioPort,
  DEFAULT_SETTINGS,
  type EngineStatus,
  type EngineTrack,
  type EngineTransportState,
} from "../backend/port";
import { useSettings } from "../settings/store";
import { transportClock } from "../video/VideoView";
import { createEngineTransport } from "./engine";
import { useEngineStatus } from "./engineStatus";
import type { LoadedTrack } from "./port";

type Sent = [command: string, ...args: unknown[]];

function fakeAudio() {
  const sent: Sent[] = [];
  const transportHandlers = new Set<(state: EngineTransportState) => void>();
  const audio: AudioPort = {
    devices: async () => [],
    midiPorts: async () => [],
    networkInterfaces: async () => [],
    status: async () => NO_DEVICE,
    onStatus: () => () => {},
    onTransport(handler) {
      transportHandlers.add(handler);
      return () => transportHandlers.delete(handler);
    },
    load: (seq, track, next) => sent.push(next ? ["load", seq, track, next] : ["load", seq, track]),
    edit: (seq, track, next, resume) =>
      sent.push(["edit", seq, track, next, resume].filter((arg) => arg !== undefined) as Sent),
    play: (seq) => sent.push(["play", seq]),
    pause: (seq) => sent.push(["pause", seq]),
    seek: (seq, position) => sent.push(["seek", seq, position]),
    setReturnToStart: (seq, enabled) => sent.push(["returnToStart", seq, enabled]),
    setLevels: (levels) => sent.push(["levels", levels]),
    setNext: (next, endAction) => sent.push(["next", next, endAction]),
    inputDevices: async () => [],
    midiInputPorts: async () => [],
    stopChasing: () => sent.push(["stopChasing"]),
    setOscEvents: async () => ({ refused: 0 }),
    onOscCommand: () => () => {},
    setTracks: () => {},
    setLoop: async () => {},
    sendLoopState: async () => {},
    sendStatus: async () => {},
    watchMeters: async () => {},
    onMeters: () => () => {},
    clearCache: async () => ({ removedBytes: 0, keptBytes: 0, failed: null }),
    setSlotMix: async () => {},
  };
  const lastSeq = () => {
    const last = sent
      .filter(
        ([command]) => command !== "levels" && command !== "next" && command !== "stopChasing",
      )
      .at(-1);
    return typeof last?.[1] === "number" ? last[1] : 0;
  };
  const emit = (state: Partial<EngineTransportState>) => {
    const full: EngineTransportState = {
      seq: lastSeq(),
      status: "stopped",
      trackId: "a",
      positionSamples: 0,
      driver: "app",
      sampleRate: 48000,
      loop: null,
      heardAtMs: null,
      ...state,
    };
    for (const handler of [...transportHandlers]) handler(full);
  };
  return { audio, sent, emit, lastSeq, listening: () => transportHandlers.size };
}

const NO_DEVICE: EngineStatus = {
  device: null,
  problem: { code: "noDevice", message: "no output device" },
  mtc: { state: "off", message: null },
  artnet: { state: "off", message: null },
  virtualMidi: true,
  timecodeIn: { state: "off", rate: null, timecode: null, problem: null, otherTrackId: null },
};
const WITH_DEVICE: EngineStatus = {
  ...NO_DEVICE,
  device: { name: "Speakers", channels: 2, sampleRate: 48000 },
  problem: null,
};

// 2 s of audio and 1 s of pre-roll at 48 kHz.
const track: LoadedTrack = {
  id: "a",
  sampleRate: 48000,
  frames: 96000,
  preRollSamples: 48000,
  mediaPath: "/music/a.wav",
  frameRate: "30",
  offsetFrames: 108000,
  ltcChannels: [],
  mainGainDb: 0,
  aux: [null, null],
};

let clock = 0;
const now = () => clock;

function setup(loaded: LoadedTrack | null = track) {
  clock = 0;
  const fake = fakeAudio();
  const transport = createEngineTransport(fake.audio, now);
  if (loaded) transport.load(loaded);
  return { ...fake, transport };
}

/** Plays from where the playhead is, as the engine would confirm it. */
function playing(fake: ReturnType<typeof setup>, positionSamples?: number) {
  fake.transport.play();
  fake.emit({
    status: "playing",
    positionSamples: positionSamples ?? fake.transport.getState().positionSamples,
  });
}

beforeEach(() => {
  useEngineStatus.setState({ status: null });
  useSettings.setState({ settings: structuredClone(DEFAULT_SETTINGS) });
});

test("the channels the file keeps LTC on go to the engine with the track", () => {
  const { transport, sent } = setup(null);
  transport.load({ ...track, ltcChannels: [1, 3] });
  expect(sent.at(-1)).toMatchObject(["load", 1, { id: "a", ltcChannels: [1, 3] }]);
  transport.setNext({ ...nextOne, ltcChannels: [2] }, "playNext");
  expect(sent.at(-1)).toMatchObject(["next", { id: "b", ltcChannels: [2] }, "playNext"]);
});

test("load puts the playhead at the pre-roll start and sends the track", () => {
  const { transport, sent } = setup();
  expect(transport.getState()).toMatchObject({
    status: "stopped",
    trackId: "a",
    positionSamples: -48000,
    sampleRate: 48000,
  });
  const expected: EngineTrack = { ...track };
  expect(sent).toEqual([["load", 1, expected]]);
  transport.load(null);
  expect(sent.at(-1)).toEqual(["load", 2, null]);
  expect(transport.getState().trackId).toBeNull();
});

test("a play pressed just before the engine is to look at the files again still starts", () => {
  const { transport, sent } = setup();
  transport.seek(24000);
  transport.play();
  transport.load(track, undefined, { positionSamples: 24000, play: true }, true);
  expect(sent.slice(-3).map(([name]) => name)).toEqual(["load", "seek", "play"]);
  expect(transport.getState()).toMatchObject({ status: "starting", positionSamples: 24000 });
});

test("a new offset for the playing track keeps the playhead where the engine plays it", () => {
  const fake = setup();
  fake.transport.seek(48000);
  playing(fake, 48000);
  fake.transport.load({ ...track, offsetFrames: 1800 });
  expect(fake.sent.at(-1)).toMatchObject(["edit", 4, { id: "a", offsetFrames: 1800 }]);
  expect(fake.transport.getState()).toMatchObject({ status: "playing", positionSamples: 48000 });
});

test.each([
  { frames: 192_000, at: 48_000, play: true },
  { frames: 24_000, at: 24_000, play: false },
])(
  "a new length for the playing track, $frames, never shows it stopped",
  ({ frames, at, play }) => {
    const fake = setup();
    fake.transport.seek(48000);
    playing(fake, 48000);
    const shown: string[] = [];
    fake.transport.subscribe((state) => shown.push(state.status));
    const resume = { positionSamples: 48000, play: true };
    fake.transport.load({ ...track, frames }, undefined, resume);
    // What stands there is for an engine that had stopped: one that plays goes on.
    expect(fake.sent.at(-1)).toMatchObject(["edit", 5, { id: "a", frames }, { ...resume, play }]);
    fake.transport.tick();
    expect(fake.transport.getState()).toMatchObject({ status: "playing", positionSamples: at });
    expect(shown).not.toContain("stopped");
    expect(shown).not.toContain("starting");
  },
);

test("a new length for a paused track loads it again where it stands", () => {
  const fake = setup();
  playing(fake, 48000);
  fake.transport.pause();
  const resume = { positionSamples: 48000, play: false };
  fake.transport.load({ ...track, frames: 192_000 }, undefined, resume);
  expect(fake.transport.getState()).toMatchObject({ status: "stopped", positionSamples: 48000 });
});

test("anything but a new timecode or length for the same music starts the playing track again from the top", () => {
  const aux = { path: "/music/b.wav", offsetSeconds: 0, gainDb: 0, muted: false };
  // The same track again, or another mix only, is loaded again as the engine does.
  const others: Partial<LoadedTrack>[] = [
    {},
    { mainGainDb: -6 },
    { id: "b" },
    { mediaPath: "/music/other.wav" },
    { ltcChannels: [2] },
    { sampleRate: 44100 },
    { preRollSamples: 0 },
    { aux: [null, aux] },
  ];
  for (const other of others) {
    const fake = setup();
    fake.transport.seek(48000);
    playing(fake, 48000);
    fake.transport.load({ ...track, ...other });
    expect(fake.transport.getState().status, JSON.stringify(other)).toBe("stopped");
  }
});

test("seek answers at once and is clamped", () => {
  const { transport, sent } = setup();
  transport.seek(1000.4);
  expect(transport.getState().positionSamples).toBe(1000);
  expect(sent.at(-1)).toEqual(["seek", 2, 1000]);
  transport.seek(999_999);
  expect(transport.getState().positionSamples).toBe(96000);
  transport.seek(-999_999);
  expect(transport.getState().positionSamples).toBe(-48000);
  const count = sent.length;
  transport.seek(Number.NaN);
  expect(sent).toHaveLength(count);
  expect(transport.getState().positionSamples).toBe(-48000);
});

test("play waits for the engine to say playing", () => {
  const fake = setup();
  fake.transport.play();
  expect(fake.sent.at(-1)).toEqual(["play", 2]);
  expect(fake.transport.getState().status).toBe("starting");
  fake.emit({ status: "playing", positionSamples: -48000 });
  expect(fake.transport.getState().status).toBe("playing");
  // Already playing, or nothing to play: nothing is sent.
  const count = fake.sent.length;
  fake.transport.play();
  expect(fake.sent).toHaveLength(count);
  const empty = setup({ ...track, id: "e", frames: 0 });
  empty.transport.play();
  expect(empty.sent.map(([command]) => command)).toEqual(["load"]);
  const none = setup(null);
  none.transport.play();
  expect(none.sent).toEqual([]);
});

test("a pause while the engine is still preparing cancels the play", () => {
  const fake = setup();
  fake.transport.play();
  const count = fake.sent.length;
  fake.transport.play();
  expect(fake.sent).toHaveLength(count);
  fake.transport.pause();
  expect(fake.sent.at(-1)).toEqual(["pause", 3]);
  expect(fake.transport.getState()).toMatchObject({ status: "stopped", positionSamples: -48000 });
  fake.emit({ status: "stopped", positionSamples: -48000 });
  expect(fake.transport.getState().status).toBe("stopped");
  // From a pause, the cancelled play goes back to paused.
  fake.transport.seek(1000);
  fake.emit({ status: "paused", positionSamples: 1000 });
  fake.transport.play();
  fake.transport.pause();
  expect(fake.transport.getState()).toMatchObject({ status: "paused", positionSamples: 1000 });
});

test("a file the engine cannot play ends the wait", () => {
  const fake = setup();
  useEngineStatus.setState({ status: WITH_DEVICE });
  fake.transport.play();
  expect(fake.transport.getState().status).toBe("starting");
  useEngineStatus.setState({
    status: { ...WITH_DEVICE, problem: { code: "media", message: "cannot decode" } },
  });
  expect(fake.transport.getState().status).toBe("stopped");
});

test("a file the engine cannot play ends the wait while a device problem comes first", () => {
  const fake = setup();
  const silent = {
    ...WITH_DEVICE,
    device: null,
    problem: { code: "deviceOpen" as const, message: "not here" },
  };
  useEngineStatus.setState({ status: silent });
  fake.transport.play();
  expect(fake.transport.getState().status).toBe("starting");
  useEngineStatus.setState({
    status: { ...silent, mediaProblem: { code: "media", message: "cannot decode" } },
  });
  expect(fake.transport.getState().status).toBe("stopped");
});

test("the last track's problem, told again before the engine took the new track, does not end the wait", () => {
  for (const field of ["problem", "mediaProblem"] as const) {
    const fake = setup();
    const told = { code: "media" as const, message: "cannot decode" };
    useEngineStatus.setState({ status: { ...WITH_DEVICE, [field]: told } });
    fake.transport.play();
    useEngineStatus.setState({ status: { ...WITH_DEVICE, [field]: { ...told }, underruns: 1 } });
    expect(fake.transport.getState().status, field).toBe("starting");
    useEngineStatus.setState({ status: WITH_DEVICE });
    useEngineStatus.setState({ status: { ...WITH_DEVICE, [field]: told } });
    expect(fake.transport.getState().status, field).toBe("stopped");
  }
});

test("a cache over its cap does not end the wait", () => {
  const fake = setup();
  useEngineStatus.setState({ status: WITH_DEVICE });
  fake.transport.play();
  useEngineStatus.setState({
    status: {
      ...WITH_DEVICE,
      problem: {
        code: "cache",
        message: "some cache files could not be removed (1); the cache may be over its cap",
      },
    },
  });
  expect(fake.transport.getState().status).toBe("starting");
});

test("moves the playhead between engine events", () => {
  const fake = setup();
  fake.transport.seek(0);
  playing(fake, 0);
  clock = 100;
  fake.transport.tick();
  expect(fake.transport.getState().positionSamples).toBe(4800);
});

test("stays at the end until the engine reports stopped", () => {
  const fake = setup();
  fake.transport.seek(90000);
  playing(fake, 90000);
  clock = 1000;
  fake.transport.tick();
  expect(fake.transport.getState()).toMatchObject({ status: "playing", positionSamples: 96000 });
  fake.emit({ status: "stopped", positionSamples: 96000 });
  expect(fake.transport.getState()).toMatchObject({ status: "stopped", positionSamples: 96000 });
});

test("ignores events older than the last command", () => {
  const fake = setup();
  fake.transport.seek(100); // seq 2
  fake.transport.seek(200); // seq 3
  fake.transport.seek(300); // seq 4
  fake.transport.seek(5000); // seq 5
  expect(fake.lastSeq()).toBe(5);
  fake.emit({ seq: 4, status: "playing", positionSamples: 300 });
  expect(fake.transport.getState()).toMatchObject({ status: "stopped", positionSamples: 5000 });
});

test("ignores events for another track", () => {
  const fake = setup();
  fake.transport.play();
  fake.emit({ trackId: "b", status: "playing", positionSamples: 777 });
  expect(fake.transport.getState()).toMatchObject({
    status: "starting",
    trackId: "a",
    positionSamples: -48000,
  });
});

test("takes the pause position from the engine", () => {
  const fake = setup();
  fake.transport.seek(0);
  playing(fake, 0);
  clock = 100;
  fake.transport.pause();
  expect(fake.transport.getState()).toMatchObject({ status: "paused", positionSamples: 4800 });
  expect(fake.sent.at(-1)).toEqual(["pause", 4]);
  fake.emit({ status: "paused", positionSamples: 4810 });
  expect(fake.transport.getState().positionSamples).toBe(4810);
  // Only the first event of that pause: a later echo after a seek does not move it.
  fake.transport.seek(2000);
  fake.emit({ status: "paused", positionSamples: 2003 });
  expect(fake.transport.getState().positionSamples).toBe(2000);
});

test("keeps the sought position when the engine echoes a rounded one", () => {
  const fake = setup();
  fake.transport.seek(1601);
  fake.emit({ status: "stopped", positionSamples: 1602 });
  expect(fake.transport.getState().positionSamples).toBe(1601);
});

test("does not jitter backwards on small corrections", () => {
  const fake = setup();
  fake.transport.seek(0);
  playing(fake, 0);
  clock = 100;
  fake.transport.tick();
  expect(fake.transport.getState().positionSamples).toBe(4800);
  // 3 ms behind the guess: the guess stands.
  fake.emit({ status: "playing", positionSamples: 4800 - 144 });
  expect(fake.transport.getState().positionSamples).toBe(4800);
  clock = 110;
  fake.transport.tick();
  expect(fake.transport.getState().positionSamples).toBe(5280);
  // 50 ms behind: the engine is believed.
  fake.emit({ status: "playing", positionSamples: 5280 - 2400 });
  expect(fake.transport.getState().positionSamples).toBe(2880);
  clock = 120;
  fake.transport.tick();
  expect(fake.transport.getState().positionSamples).toBe(2880 + 480);
});

test("seek while playing moves the guess at once", () => {
  const fake = setup();
  fake.transport.seek(0);
  playing(fake, 0);
  clock = 100;
  fake.transport.seek(48000);
  expect(fake.transport.getState()).toMatchObject({ status: "playing", positionSamples: 48000 });
  // It waits there until the engine hears the new place, then runs from it.
  clock = 200;
  fake.transport.tick();
  expect(fake.transport.getState().positionSamples).toBe(48000);
  fake.emit({ status: "playing", positionSamples: 48000 });
  clock = 300;
  fake.transport.tick();
  expect(fake.transport.getState().positionSamples).toBe(48000 + 4800);
});

// 40 ms of output latency at 48 kHz is 1920 samples.
test("does not step back behind the start after play", () => {
  const fake = setup();
  fake.transport.seek(48000);
  fake.transport.play();
  fake.emit({ status: "playing", positionSamples: 46080 });
  expect(fake.transport.getState()).toMatchObject({ status: "playing", positionSamples: 48000 });
  clock = 30;
  fake.transport.tick();
  expect(fake.transport.getState().positionSamples).toBe(48000);
  fake.emit({ status: "playing", positionSamples: 47520 });
  expect(fake.transport.getState().positionSamples).toBe(48000);
});

test("does not step back behind a seek while playing", () => {
  const fake = setup();
  fake.transport.seek(0);
  playing(fake, 0);
  clock = 500;
  fake.transport.tick();
  fake.transport.seek(48000);
  fake.emit({ status: "playing", positionSamples: 46080 });
  expect(fake.transport.getState().positionSamples).toBe(48000);
  clock = 530;
  fake.transport.tick();
  expect(fake.transport.getState().positionSamples).toBe(48000);
  // An event from before the seek is ignored, as ever.
  fake.emit({ seq: fake.lastSeq() - 1, status: "playing", positionSamples: 24000 });
  expect(fake.transport.getState().positionSamples).toBe(48000);
});

test("moves on once the heard position passes the start", () => {
  const fake = setup();
  fake.transport.seek(48000);
  fake.transport.play();
  fake.emit({ status: "playing", positionSamples: 46080 });
  expect(fake.transport.getState().positionSamples).toBe(48000);
  clock = 60;
  fake.emit({ status: "playing", positionSamples: 48960 });
  expect(fake.transport.getState().positionSamples).toBe(48960);
  clock = 160;
  fake.transport.tick();
  expect(fake.transport.getState().positionSamples).toBe(48960 + 4800);
  // A later pause and play holds at the new start again.
  fake.transport.pause();
  fake.emit({ status: "paused", positionSamples: 53760 });
  fake.transport.play();
  fake.emit({ status: "playing", positionSamples: 51840 });
  expect(fake.transport.getState().positionSamples).toBe(53760);
});

test("follows an engine pause it did not ask for", () => {
  const fake = setup();
  fake.transport.seek(0);
  playing(fake, 0);
  clock = 500;
  fake.transport.tick();
  // The device went away: the engine pauses on its own, with the seq it already had.
  fake.emit({ status: "paused", positionSamples: 23000 });
  expect(fake.transport.getState()).toMatchObject({ status: "paused", positionSamples: 23000 });
  clock = 900;
  fake.transport.tick();
  expect(fake.transport.getState().positionSamples).toBe(23000);
});

test("return to start moves a local pause back", () => {
  const fake = setup();
  fake.transport.setReturnToStart(true);
  expect(fake.sent.at(-1)).toEqual(["returnToStart", 2, true]);
  fake.transport.seek(1000);
  playing(fake, 1000);
  clock = 300;
  fake.transport.pause();
  expect(fake.transport.getState()).toMatchObject({ status: "paused", positionSamples: 1000 });
  fake.emit({ status: "paused", positionSamples: 1000 });
  // A seek while playing moves where it returns to.
  fake.transport.play();
  fake.emit({ status: "playing", positionSamples: 1000 });
  fake.transport.seek(30000);
  clock = 600;
  fake.transport.pause();
  expect(fake.transport.getState().positionSamples).toBe(30000);
});

test("reports engine none without a device and audio with one", () => {
  const fake = setup();
  const seen: string[] = [];
  fake.transport.subscribe((state) => seen.push(state.engine));
  expect(fake.transport.getState().engine).toBe("none");
  useEngineStatus.setState({ status: WITH_DEVICE });
  expect(fake.transport.getState().engine).toBe("audio");
  useEngineStatus.setState({ status: NO_DEVICE });
  expect(fake.transport.getState().engine).toBe("none");
  expect(seen).toEqual(["audio", "none"]);
});

test("dispose stops listening", () => {
  const fake = setup();
  expect(fake.listening()).toBe(1);
  const seen: string[] = [];
  fake.transport.subscribe((state) => seen.push(state.engine));
  fake.transport.dispose();
  expect(fake.listening()).toBe(0);
  useEngineStatus.setState({ status: WITH_DEVICE });
  expect(fake.transport.getState().engine).toBe("none");
  expect(seen).toEqual([]);
});

// A second track of 1 s with 0.5 s of pre-roll at 44.1 kHz, so a move is easy to see.
const nextOne: LoadedTrack = {
  id: "b",
  sampleRate: 44100,
  frames: 44100,
  preRollSamples: 22050,
  mediaPath: "/music/b.wav",
  frameRate: "25",
  offsetFrames: 90000,
  ltcChannels: [],
  mainGainDb: 0,
  aux: [null, null],
};

test("sends the next track and its end action", () => {
  const fake = setup();
  fake.transport.setNext(nextOne, "playNext");
  expect(fake.sent.at(-1)).toEqual(["next", { ...nextOne }, "playNext"]);
  fake.transport.setNext(null, "stop");
  expect(fake.sent.at(-1)).toEqual(["next", null, "stop"]);
  // No seq: it changes nothing about the transport.
  expect(fake.lastSeq()).toBe(1);
  expect(fake.transport.getState()).toMatchObject({ trackId: "a", status: "stopped" });
});

test("load clears the next track", () => {
  const fake = setup();
  fake.transport.setNext(nextOne, "advance");
  fake.transport.load(track);
  // The engine forgets it on load as well; a move to it is no longer expected.
  fake.emit({ trackId: "b", status: "stopped", positionSamples: -22050 });
  expect(fake.transport.getState().trackId).toBe("a");
});

test("a load carries its next track, and the same promise after it sends nothing", () => {
  const fake = setup(null);
  fake.transport.load(track, { next: nextOne, endAction: "playNext" });
  expect(fake.sent).toEqual([
    ["load", 1, { ...track }, { next: { ...nextOne }, endAction: "playNext" }],
  ]);
  fake.transport.setNext({ ...nextOne }, "playNext");
  expect(fake.sent).toHaveLength(1);
  fake.transport.setNext(nextOne, "advance");
  expect(fake.sent.at(-1)).toEqual(["next", { ...nextOne }, "advance"]);
});

test("a load that carries no next track still sends the next command after it", () => {
  const fake = setup(null);
  const nexts = () => fake.sent.filter(([command]) => command === "next");
  fake.transport.load(track, { next: null, endAction: "playNext" });
  // The engine takes a load with no next track as a plain load, which leaves the old one's
  // music in place: only the next command clears it.
  fake.transport.setNext(null, "playNext");
  fake.transport.setNext(null, "playNext");
  expect(nexts()).toEqual([["next", null, "playNext"]]);
});

test("the next track a load carries is followed when the engine moves on to it", () => {
  const fake = setup(null);
  fake.transport.load(track, { next: nextOne, endAction: "playNext" });
  playing(fake, 90000);
  fake.emit({ trackId: "b", status: "playing", positionSamples: -22050 });
  expect(fake.transport.getState()).toMatchObject({ trackId: "b", sampleRate: 44100 });
});

test("a load that carries a stop promises nothing, and no track carries nothing", () => {
  const fake = setup(null);
  fake.transport.load(track, { next: nextOne, endAction: "stop" });
  expect(fake.sent.at(-1)).toEqual([
    "load",
    1,
    { ...track },
    { next: { ...nextOne }, endAction: "stop" },
  ]);
  playing(fake, 90000);
  fake.emit({ trackId: "b", status: "playing", positionSamples: -22050 });
  expect(fake.transport.getState().trackId).toBe("a");
  fake.transport.load(null, { next: nextOne, endAction: "playNext" });
  expect(fake.sent.at(-1)).toEqual(["load", 3, null]);
});

test("takes over the next track when the engine moves on", () => {
  const fake = setup();
  fake.transport.setNext(nextOne, "playNext");
  fake.transport.seek(90000);
  playing(fake, 90000);
  const seen: (string | null)[] = [];
  fake.transport.subscribe((state) => seen.push(state.trackId));
  clock = 100;
  fake.emit({ trackId: "b", status: "playing", positionSamples: -22000, sampleRate: 48000 });
  expect(fake.transport.getState()).toMatchObject({
    trackId: "b",
    status: "playing",
    positionSamples: -22000,
    sampleRate: 44100,
  });
  expect(seen).toEqual(["b"]);
  // The playhead now runs in the next track's samples and up to its end.
  clock = 200;
  fake.transport.tick();
  expect(fake.transport.getState().positionSamples).toBe(-22000 + 4410);
  fake.transport.seek(999_999);
  expect(fake.transport.getState().positionSamples).toBe(44100);
  // The promise is used up.
  fake.emit({ trackId: "b", status: "playing", positionSamples: 44100 });
  fake.emit({ trackId: "a", status: "playing", positionSamples: 0 });
  expect(fake.transport.getState().trackId).toBe("b");
});

test("a retime keeps the next track the engine has, which it may move on to before the next command", () => {
  const fake = setup();
  fake.transport.setNext(nextOne, "playNext");
  fake.transport.seek(90000);
  playing(fake, 90000);
  // The same promise: the engine keeps it, so nothing more is sent.
  fake.transport.load({ ...track, offsetFrames: 1800 }, { next: nextOne, endAction: "playNext" });
  expect(fake.sent.at(-1)).toEqual(["edit", 4, { ...track, offsetFrames: 1800 }]);
  fake.transport.load({ ...track, offsetFrames: 3600 }, { next: null, endAction: "playNext" });
  expect(fake.sent.slice(-2).map(([command]) => command)).toEqual(["edit", "next"]);
  fake.emit({ trackId: "b", status: "playing", positionSamples: -22000, sampleRate: 48000 });
  expect(fake.transport.getState().trackId).toBe("b");
});

test("takes over the next track while it waits at the start of a play", () => {
  const fake = setup();
  fake.transport.setNext(nextOne, "playNext");
  fake.transport.seek(95000);
  fake.transport.play();
  // The heard position is still behind the start: the playhead is held at 95000.
  fake.emit({ status: "playing", positionSamples: 94000 });
  expect(fake.transport.getState().positionSamples).toBe(95000);
  fake.emit({ trackId: "b", status: "playing", positionSamples: -21000 });
  expect(fake.transport.getState()).toMatchObject({ trackId: "b", positionSamples: -21000 });
  clock = 100;
  fake.transport.tick();
  expect(fake.transport.getState().positionSamples).toBe(-21000 + 4410);
});

test("goes to the next track and waits when the engine says so", () => {
  const fake = setup();
  fake.transport.setNext(nextOne, "advance");
  playing(fake, 90000);
  fake.emit({ trackId: "b", status: "stopped", positionSamples: -22050 });
  expect(fake.transport.getState()).toMatchObject({
    trackId: "b",
    status: "stopped",
    positionSamples: -22050,
  });
  clock = 500;
  fake.transport.tick();
  expect(fake.transport.getState().positionSamples).toBe(-22050);
  // Play from there plays the new track.
  fake.transport.play();
  expect(fake.sent.at(-1)?.[0]).toBe("play");
  expect(fake.transport.getState().status).toBe("starting");
});

test("a Play Next the engine holds until the music is prepared can be paused", () => {
  const fake = setup();
  fake.transport.setNext(nextOne, "playNext");
  playing(fake, 90000);
  fake.emit({ trackId: "b", status: "stopped", positionSamples: -22050, playPending: true });
  expect(fake.transport.getState()).toMatchObject({ trackId: "b", status: "starting" });
  fake.transport.pause();
  expect(fake.sent.at(-1)?.[0]).toBe("pause");
  expect(fake.transport.getState().status).toBe("stopped");
  fake.emit({ trackId: "b", status: "stopped", positionSamples: -22050 });
  expect(fake.transport.getState().status).toBe("stopped");
});

test("a play the engine holds for the music stays starting", () => {
  const fake = setup();
  fake.transport.play();
  fake.emit({ status: "stopped", positionSamples: -48000, playPending: true });
  expect(fake.transport.getState().status).toBe("starting");
  fake.emit({ status: "playing", positionSamples: -48000 });
  expect(fake.transport.getState().status).toBe("playing");
});

test("ignores a move to a track it was not told about", () => {
  const fake = setup();
  fake.transport.setNext(nextOne, "playNext");
  playing(fake, 90000);
  fake.emit({ trackId: "c", status: "playing", positionSamples: 0 });
  expect(fake.transport.getState()).toMatchObject({ trackId: "a", positionSamples: 90000 });
});

test("ignores a stale move after the user chose another track", () => {
  const fake = setup();
  fake.transport.setNext(nextOne, "playNext"); // the engine still has seq 1
  fake.transport.seek(1000); // seq 2
  fake.transport.play(); // seq 3
  fake.transport.load({ ...track, id: "c" }); // seq 4
  expect(fake.lastSeq()).toBe(4);
  fake.emit({ seq: 3, trackId: "b", status: "playing", positionSamples: -22050 });
  expect(fake.transport.getState()).toMatchObject({ trackId: "c", status: "stopped" });
  // And with the right seq too: the load dropped the promise.
  fake.emit({ seq: 4, trackId: "b", status: "playing", positionSamples: -22050 });
  expect(fake.transport.getState().trackId).toBe("c");
});

test("the transport follows an earlier promise the engine moved to", () => {
  const fake = setup();
  fake.transport.setNext(nextOne, "playNext");
  // The track after A changed, but the engine had already moved on to the first promise.
  fake.transport.setNext({ ...nextOne, id: "c", sampleRate: 32000 }, "playNext");
  playing(fake, 90000);
  fake.emit({ trackId: "b", status: "playing", positionSamples: -22050 });
  expect(fake.transport.getState()).toMatchObject({ trackId: "b", sampleRate: 44100 });
});

test("a promise made before a load is not followed", () => {
  const fake = setup();
  fake.transport.setNext(nextOne, "playNext");
  fake.transport.load({ ...track, id: "x" });
  fake.emit({ seq: 0, trackId: "b", status: "playing", positionSamples: 0 });
  fake.emit({ trackId: "b", status: "playing", positionSamples: 0 });
  expect(fake.transport.getState().trackId).toBe("x");
});

test("a stop promise does not forget the tracks already promised", () => {
  const fake = setup();
  fake.transport.setNext(nextOne, "playNext");
  fake.transport.setNext(null, "stop");
  playing(fake, 90000);
  fake.emit({ trackId: "b", status: "playing", positionSamples: -22050 });
  expect(fake.transport.getState().trackId).toBe("b");
});

test("only the last four promised tracks are remembered", () => {
  const fake = setup();
  for (const id of ["b", "c", "d", "e", "f"]) {
    fake.transport.setNext({ ...nextOne, id }, "playNext");
  }
  playing(fake, 90000);
  fake.emit({ trackId: "b", status: "playing", positionSamples: -22050 });
  expect(fake.transport.getState().trackId).toBe("a");
  fake.emit({ trackId: "c", status: "playing", positionSamples: -22050 });
  expect(fake.transport.getState().trackId).toBe("c");
});

test("the same promise is sent once until a load", () => {
  const fake = setup();
  const nexts = () => fake.sent.filter(([command]) => command === "next").length;
  fake.transport.setNext(nextOne, "playNext");
  fake.transport.setNext({ ...nextOne }, "playNext");
  expect(nexts()).toBe(1);
  fake.transport.setNext({ ...nextOne, offsetFrames: 1 }, "playNext");
  expect(nexts()).toBe(2);
  fake.transport.setNext({ ...nextOne, offsetFrames: 1 }, "advance");
  expect(nexts()).toBe(3);
  fake.transport.setNext({ ...nextOne, offsetFrames: 1 }, "advance");
  expect(nexts()).toBe(3);
  // A load makes the engine forget the promise, so it is sent again.
  fake.transport.load(track);
  fake.transport.setNext({ ...nextOne, offsetFrames: 1 }, "advance");
  expect(nexts()).toBe(4);
  // So does moving on by itself.
  fake.emit({ trackId: "b", status: "stopped", positionSamples: -22050 });
  fake.transport.setNext({ ...nextOne, offsetFrames: 1 }, "advance");
  expect(nexts()).toBe(5);
});

test("the driver is the app until the engine says it chases", () => {
  const fake = setup();
  expect(fake.transport.getState().driver).toBe("app");
  fake.emit({ status: "playing", positionSamples: 100, driver: "chase" });
  expect(fake.transport.getState()).toMatchObject({ driver: "chase", status: "playing" });
  fake.emit({ status: "paused", positionSamples: 100, driver: "app" });
  expect(fake.transport.getState()).toMatchObject({ driver: "app", status: "paused" });
  // An event without the field comes from an engine that never chases.
  fake.emit({ status: "playing", positionSamples: 200 });
  expect(fake.transport.getState().driver).toBe("app");
});

test("play and pause while chasing stop the chase and send no transport command", () => {
  const fake = setup();
  fake.emit({ status: "playing", positionSamples: 100, driver: "chase" });
  const before = fake.sent.length;
  fake.transport.pause();
  fake.transport.play();
  expect(fake.sent.slice(before)).toEqual([["stopChasing"], ["stopChasing"]]);
  // The state is the engine's to change.
  expect(fake.transport.getState()).toMatchObject({ driver: "chase", status: "playing" });
});

test.each(["playing", "paused"] as const)(
  "a seek while chasing (%s) stops the chase and does not move the playhead",
  (status) => {
    const fake = setup();
    fake.emit({ status, positionSamples: 100, driver: "chase" });
    const before = fake.sent.length;
    fake.transport.seek(5000);
    fake.transport.seek(Number.NEGATIVE_INFINITY);
    expect(fake.sent.slice(before)).toEqual([["stopChasing"], ["stopChasing"]]);
    expect(fake.transport.getState()).toMatchObject({
      driver: "chase",
      status,
      positionSamples: 100,
    });
    // Nothing of the seek is left to hold the playhead back once the chase is off.
    fake.emit({ seq: 0, status, positionSamples: 130, driver: "app" });
    expect(fake.transport.getState()).toMatchObject({
      driver: "app",
      status,
      positionSamples: 130,
    });
    fake.transport.seek(5000);
    expect(fake.sent.at(-1)).toEqual(["seek", fake.lastSeq(), 5000]);
    expect(fake.transport.getState().positionSamples).toBe(5000);
  },
);

test("a play waiting for its seq does not stick when the engine turns to chase", () => {
  const fake = setup();
  fake.transport.play();
  expect(fake.transport.getState().status).toBe("starting");
  // The engine started chasing and has not yet applied the play: its seq is older.
  fake.emit({ seq: 0, status: "playing", positionSamples: 1200, driver: "chase" });
  expect(fake.transport.getState()).toMatchObject({
    status: "playing",
    driver: "chase",
    positionSamples: 1200,
  });
  // The button works at once: it stops the chase instead of waiting.
  fake.transport.pause();
  expect(fake.sent.at(-1)).toEqual(["stopChasing"]);
  // And the engine, back in Follow, answers with the app's own seq.
  fake.emit({ seq: fake.lastSeq(), status: "paused", positionSamples: 1300, driver: "app" });
  expect(fake.transport.getState()).toMatchObject({ driver: "app", status: "paused" });
});

test("the transport stays usable after a chase ends with an older seq", () => {
  const fake = setup();
  fake.transport.seek(500);
  fake.transport.seek(600);
  fake.emit({ seq: 0, status: "playing", positionSamples: 700, driver: "chase" });
  // Leaving the chase is accepted even when its seq trails what was sent.
  fake.emit({ seq: 0, status: "paused", positionSamples: 710, driver: "app" });
  expect(fake.transport.getState()).toMatchObject({ driver: "app", status: "paused" });
  fake.transport.play();
  expect(fake.sent.at(-1)?.[0]).toBe("play");
});

test.each(["playNext", "advance"] as const)(
  "the driver returns to the app when the engine moves to the %s track out of a chase",
  (endAction) => {
    const fake = setup();
    fake.transport.setNext(nextOne, endAction);
    fake.emit({ status: "playing", positionSamples: 90000, driver: "chase" });
    expect(fake.transport.getState().driver).toBe("chase");
    fake.emit({ trackId: "b", status: "playing", positionSamples: -22000, driver: "app" });
    expect(fake.transport.getState()).toMatchObject({
      trackId: "b",
      driver: "app",
      status: "playing",
      positionSamples: -22000,
    });
    // The button works as usual again.
    fake.transport.pause();
    expect(fake.sent.at(-1)?.[0]).toBe("pause");
  },
);

test("a chase event of an unknown track leaves the shown track but applies the driver", () => {
  const fake = setup();
  fake.transport.setNext(nextOne, "playNext");
  fake.emit({ status: "playing", positionSamples: 90000, driver: "chase" });
  fake.emit({ trackId: "zzz", status: "stopped", positionSamples: 0, driver: "app" });
  expect(fake.transport.getState()).toMatchObject({ trackId: "a", driver: "app" });
});

test("the playhead follows a chase that moves it while it stands, with no new seq", () => {
  const fake = setup();
  fake.transport.seek(500);
  for (const status of ["stopped", "paused"] as const) {
    for (const positionSamples of [19200, 96000, 4800]) {
      fake.emit({ seq: 0, status, positionSamples, driver: "chase" });
      expect(fake.transport.getState()).toMatchObject({ status, positionSamples });
    }
  }
  // With the chase off, it plays from there.
  fake.emit({ seq: 0, status: "paused", positionSamples: 4800, driver: "app" });
  fake.transport.play();
  expect(fake.transport.getState()).toMatchObject({ status: "starting", positionSamples: 4800 });
});

describe.each(["chase", "app"] as const)("a position not heard yet, driven by %s", (driver) => {
  beforeEach(() => {
    vi.spyOn(Date, "now").mockImplementation(() => 1_000_000 + clock);
  });
  afterEach(() => {
    vi.mocked(Date.now).mockRestore();
  });

  const playing = () => {
    const fake = setup();
    fake.transport.seek(0);
    fake.transport.play();
    fake.emit({ status: "playing", positionSamples: 4800, driver, heardAtMs: 1_000_000 });
    return fake;
  };

  test("the playhead waits there from the first play on", () => {
    const fake = setup();
    fake.transport.seek(4800);
    fake.transport.play();
    fake.emit({ status: "playing", positionSamples: 4800, driver, heardAtMs: 1_000_100 });
    for (clock = 0; clock <= 100; clock += 10) {
      fake.transport.tick();
      expect(fake.transport.getState().positionSamples).toBe(4800);
    }
    clock = 150;
    fake.transport.tick();
    expect(fake.transport.getState().positionSamples).toBe(7200);
  });

  test.each([7200, 9600])("it stands with the device until %s is heard, never back", (at) => {
    const fake = playing();
    // Every report tells the place the music comes back at, and when.
    const seen: number[] = [];
    for (clock = 50; clock <= 300; clock += 10) {
      if (clock < 250 && clock % 50 === 0) {
        fake.emit({ status: "playing", positionSamples: at, driver, heardAtMs: 1_000_250 });
      }
      fake.transport.tick();
      seen.push(fake.transport.getState().positionSamples);
    }
    expect(seen).toEqual([...seen].sort((a, b) => a - b));
    expect(seen.slice(0, 15)).toEqual(Array(15).fill(7200));
    expect(seen[20]).toBe(at);
    expect(seen.at(-1)).toBe(at + 2400);
  });

  test("the playhead goes on evenly past a report of what is rendered, not heard yet", () => {
    const fake = playing();
    for (clock = 10; clock <= 200; clock += 10) {
      // As after a change that moves no music, with 100 ms of latency.
      if (clock === 50) {
        fake.emit({ status: "playing", positionSamples: 12000, driver, heardAtMs: 1_000_150 });
      }
      fake.transport.tick();
      expect(fake.transport.getState().positionSamples).toBe(4800 + clock * 48);
    }
  });
});

const savedMode = () => useSettings.getState().settings.timecodeIn.mode;

const chasing = () => {
  const settings = structuredClone(DEFAULT_SETTINGS);
  settings.timecodeIn = { ...settings.timecodeIn, source: "artnet", mode: "chase" };
  useSettings.setState({ settings });
  const fake = setup();
  fake.emit({ status: "playing", positionSamples: 100, driver: "chase" });
  return fake;
};

test.each([
  ["play", (fake: ReturnType<typeof setup>) => fake.transport.play()],
  ["pause", (fake: ReturnType<typeof setup>) => fake.transport.pause()],
  ["seek", (fake: ReturnType<typeof setup>) => fake.transport.seek(5000)],
  ["stop chasing", (fake: ReturnType<typeof setup>) => fake.transport.stopChasing()],
])("%s while chasing saves Follow, so a later save does not chase again", (_, press) => {
  const fake = chasing();
  press(fake);
  expect(savedMode()).toBe("follow");
});

test("the transport does not touch a Follow setting", () => {
  const fake = setup();
  const settings = useSettings.getState().settings;
  fake.transport.pause();
  fake.transport.stopChasing();
  expect(useSettings.getState().settings).toBe(settings);
});

test("the video clock gets the moment the engine hears its position", () => {
  const fake = setup();
  fake.transport.seek(0);
  fake.transport.play();
  fake.emit({ status: "playing", positionSamples: 4800, heardAtMs: 1_000 });
  const state = fake.transport.getState();
  expect(state).toMatchObject({ positionSamples: 4800, heardAtMs: 1_000 });
  expect(transportClock(state, "a", 1_050)).toMatchObject({
    positionSamples: 4800,
    heardAtMs: 1_000,
  });
  expect(transportClock(state, "b", 1_050).heardAtMs).toBeNull();
});

test("a guessed position is heard when the engine's line says", () => {
  const fake = setup();
  fake.transport.seek(0);
  fake.transport.play();
  fake.emit({ status: "playing", positionSamples: 4800, heardAtMs: 1_000 });
  clock = 100;
  fake.transport.tick();
  const state = fake.transport.getState();
  expect(state.positionSamples).toBe(9600);
  const heardFor = (positionSamples: number) => 1_000 + ((positionSamples - 4800) * 1000) / 48000;
  expect(Math.abs((state.heardAtMs ?? 0) - heardFor(state.positionSamples))).toBeLessThanOrEqual(2);
  // A small correction is not shown, but its moment is: the pair still agrees.
  fake.emit({ status: "playing", positionSamples: 9700, heardAtMs: 1_110 });
  const corrected = fake.transport.getState();
  expect(corrected.positionSamples).toBe(9600);
  expect(Math.abs((corrected.heardAtMs ?? 0) - (1_110 - (100 * 1000) / 48000))).toBeLessThanOrEqual(
    2,
  );
});

test("a position held at a seek is heard after the engine's", () => {
  const fake = setup();
  fake.transport.seek(0);
  fake.transport.play();
  fake.emit({ status: "playing", positionSamples: 0, heardAtMs: 1_000 });
  clock = 100;
  fake.transport.seek(48000);
  expect(fake.transport.getState().heardAtMs).toBeNull();
  // 40 ms of output latency: 46080 is heard at 2000, so 48000 at 2040.
  fake.emit({ status: "playing", positionSamples: 46080, heardAtMs: 2_000 });
  expect(fake.transport.getState()).toMatchObject({ positionSamples: 48000, heardAtMs: 2_040 });
});

test("the heard moment is null unless playing", () => {
  const fake = setup();
  expect(fake.transport.getState().heardAtMs ?? null).toBeNull();
  fake.transport.seek(0);
  fake.transport.play();
  fake.emit({ status: "playing", positionSamples: 4800, heardAtMs: 1_000 });
  fake.emit({ status: "paused", positionSamples: 9600, heardAtMs: null });
  expect(fake.transport.getState()).toMatchObject({ status: "paused", heardAtMs: null });
  fake.transport.load(track);
  expect(fake.transport.getState().heardAtMs).toBeNull();
});

test("a track whose music is still being prepared does not play", () => {
  const fake = setup();
  const preparing = (trackId: string) =>
    useEngineStatus.setState({
      status: { ...WITH_DEVICE, preparing: { trackId, progress: 0.42 } },
    });
  preparing("a");
  fake.transport.play();
  expect(fake.sent.map(([command]) => command)).toEqual(["load"]);
  expect(fake.transport.getState().status).toBe("stopped");
  // Stopping a chase is never held.
  fake.emit({ driver: "chase" });
  fake.transport.play();
  expect(fake.sent.at(-1)).toEqual(["stopChasing"]);
  fake.emit({ driver: "app" });
  // Another track's music being prepared does not hold this one.
  preparing("b");
  fake.transport.play();
  expect(fake.sent.at(-1)).toEqual(["play", 2]);
});
