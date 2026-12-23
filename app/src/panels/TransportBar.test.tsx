import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { expect, test } from "vitest";
import { MemoryBackend } from "../backend/memory";
import type {
  AudioPort,
  EngineLevels,
  EngineStatus,
  MediaAnalysis,
  MediaReason,
  Settings,
} from "../backend/port";
import { DEFAULT_LTC_SLOT } from "../backend/port";
import { useDocument } from "../document/store";
import { updateSection, useSettings } from "../settings/store";
import { installPageGuards } from "../shell/guards";
import { runAction } from "../shortcuts/actions";
import { setShowMode } from "../show/showMode";
import { openApp, sampleProject } from "../test/app";
import { cueOf } from "../test/cues";
import { shellLevels } from "../test/shell";
import { sampleAtFrame } from "../timecode/timecode";
import { createEngineTransport } from "../transport/engine";
import { useEngineStatus } from "../transport/engineStatus";
import { loopFor, useLoops } from "../transport/loop";
import { createMockTransport } from "../transport/mock";
import type { Transport, TransportState } from "../transport/port";
import { setVolumeFromOsc, volumeFromOsc } from "../transport/volume";
import { useUi } from "./ui";

const bar = () => within(screen.getByTestId("transport-bar"));
const selectedName = () => screen.getByRole("option", { selected: true }).textContent;

function silence(sampleRate: number, seconds: number): MediaAnalysis {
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

async function openTrack(
  change: Record<string, unknown> = {},
  backend = new MemoryBackend(),
  playhead?: Transport,
) {
  const doc = sampleProject(["/music/song.wav"]);
  const [track] = doc.tracks;
  if (track) Object.assign(track, change);
  const app = await openApp(doc, backend, playhead);
  const { transport } = app.services;
  await waitFor(() => expect(transport.getState().trackId).toBe(track?.id));
  await screen.findByTestId("timeline-wave");
  return { ...app, transport, position: () => transport.getState().positionSamples };
}

test("nudges move by 1 frame, 10 frames and 5 seconds of the track's rate", async () => {
  const backend = new MemoryBackend();
  backend.seedMedia("/music/song.wav", silence(44100, 60));
  const { user, position, transport } = await openTrack({ frameRate: "29.97" }, backend);
  expect(transport.getState().sampleRate).toBe(44100);
  const at = (frame: number) => sampleAtFrame(frame, 44100, "29.97");

  await user.keyboard("{ArrowRight}");
  expect(position()).toBe(1472);
  await user.keyboard("{Shift>}{ArrowRight}{/Shift}");
  expect(position()).toBe(at(11));
  await user.keyboard("{Control>}{ArrowRight}{/Control}");
  expect(position()).toBe(at(161));
  await user.keyboard("{ArrowLeft}");
  expect(position()).toBe(at(160));
  await user.keyboard("{Shift>}{ArrowLeft}{/Shift}");
  expect(position()).toBe(at(150));
  await user.keyboard("{Control>}{ArrowLeft}{/Control}");
  expect(position()).toBe(0);
  await user.keyboard("{ArrowLeft}");
  expect(position()).toBe(0);
  // From between two frames, a step back lands on the frame before the one being shown.
  act(() => transport.seek(at(20) + 700));
  await user.keyboard("{ArrowLeft}");
  expect(position()).toBe(at(19));
});

test("the comma key returns to the pre-roll start", async () => {
  const { user, position, transport } = await openTrack({ preRollSeconds: 5 });
  expect(position()).toBe(-240000);
  act(() => transport.seek(100000));
  await user.keyboard(",");
  expect(position()).toBe(-240000);
  act(() => transport.seek(100000));
  await user.click(bar().getByRole("button", { name: "Go to start" }));
  expect(position()).toBe(-240000);
});

test("< and > select the neighbouring track and stop at the ends", async () => {
  const { user } = await openApp(sampleProject(["/m/a.wav", "/m/b.wav", "/m/c.wav"]));
  expect(selectedName()).toBe("1a");
  await user.keyboard(">");
  expect(selectedName()).toBe("2b");
  await user.keyboard(">>");
  expect(selectedName()).toBe("3c");
  await user.keyboard("<<<");
  expect(selectedName()).toBe("1a");
});

test("with the page guards installed, the app's own shortcuts still run", async () => {
  const uninstall = installPageGuards(window);
  try {
    const { user } = await openApp(sampleProject(["/m/a.wav", "/m/b.wav"]));
    await user.keyboard(">");
    expect(selectedName()).toBe("2b");
    await user.keyboard("<");
    expect(selectedName()).toBe("1a");
    const reload = new KeyboardEvent("keydown", { key: "F5", bubbles: true, cancelable: true });
    document.body.dispatchEvent(reload);
    expect(reload.defaultPrevented).toBe(true);
  } finally {
    uninstall();
  }
});

test("elapsed is negative in the pre-roll and remaining counts to zero", async () => {
  const { transport } = await openTrack({ preRollSeconds: 5 });
  expect(bar().getByTestId("elapsed").textContent).toBe("-0:05");
  expect(bar().getByTestId("remaining").textContent).toBe("1:05");
  act(() => transport.seek(48000 * 12.5));
  expect(bar().getByTestId("elapsed").textContent).toBe("0:12");
  expect(bar().getByTestId("remaining").textContent).toBe("0:48");
  act(() => transport.seek(1e9));
  expect(bar().getByTestId("elapsed").textContent).toBe("1:00");
  expect(bar().getByTestId("remaining").textContent).toBe("0:00");
  expect(bar().getByText("song")).toBeTruthy();
});

test("the progress bar seeks to the nearest frame", async () => {
  const { position } = await openTrack({ preRollSeconds: 5 });
  const slider = bar().getByRole("slider", { name: "Position" }) as HTMLInputElement;
  expect(slider.min).toBe("-240000");
  expect(slider.max).toBe("2880000");
  expect(slider.value).toBe("-240000");
  fireEvent.change(slider, { target: { value: "363600" } });
  expect(position()).toBe(363200);
  expect(slider.value).toBe("363200");
});

test("Play and Space start and pause, and the button says what it will do", async () => {
  const { user, transport } = await openTrack();
  await user.click(bar().getByRole("button", { name: "Play" }));
  expect(transport.getState().status).toBe("playing");
  await user.click(bar().getByRole("button", { name: "Pause" }));
  expect(transport.getState().status).toBe("paused");
  expect(bar().getByRole("button", { name: "Play" })).toBeTruthy();
  // The button still has the focus: Space must not also press it.
  await user.keyboard(" ");
  expect(transport.getState().status).toBe("playing");
  await user.keyboard(" ");
  expect(transport.getState().status).toBe("paused");
});

async function labelWhilePlaying(playFirst: boolean) {
  const doc = sampleProject(["/music/song.wav"]);
  doc.cues = [cueOf(doc, "a", 30)];
  const app = await openApp(doc, new MemoryBackend());
  const { transport } = app.services;
  await waitFor(() => expect(transport.getState().trackId).toBe(doc.tracks[0]?.id));
  await act(() => updateSection("cues", { pauseWhileLabelling: true }));
  act(() => useDocument.getState().selectCues(["a"]));
  if (playFirst) act(() => transport.play());
  act(() => runAction("labelCue", app.services));
  expect(transport.getState().status).not.toBe("playing");
  return { ...app, transport };
}

test("clicking Play while labelling has paused the music leaves it playing", async () => {
  const { user, transport } = await labelWhilePlaying(true);
  const field = within(screen.getByRole("grid")).getByRole("textbox");
  expect(document.activeElement).toBe(field);
  // A real click: pointerdown on the button, the cell's blur, then the click.
  await user.click(bar().getByRole("button", { name: "Play" }));
  expect(document.activeElement).not.toBe(field);
  expect(transport.getState().status).toBe("playing");
});

test("clicking Play while labelling music that was already paused plays it", async () => {
  const { user, transport } = await labelWhilePlaying(false);
  await user.click(bar().getByRole("button", { name: "Play" }));
  expect(transport.getState().status).toBe("playing");
});

test("return to start on stop is a saved setting, toggled by its button and by R", async () => {
  const backend = new MemoryBackend();
  let clock = 0;
  const mock = createMockTransport(() => clock);
  const { user, transport, position } = await openTrack({}, backend, mock);
  const toggle = bar().getByRole("button", { name: "Return to start on stop" });
  expect(toggle.getAttribute("aria-pressed")).toBe("false");
  await user.click(toggle);
  expect(toggle.getAttribute("aria-pressed")).toBe("true");
  expect((await backend.loadSettings()).returnToStartOnStop).toBe(true);

  act(() => transport.seek(48000));
  await user.keyboard(" ");
  clock += 1000;
  act(() => mock.tick());
  expect(position()).toBe(96000);
  await user.keyboard(" ");
  expect(position()).toBe(48000);

  await user.keyboard("r");
  expect(toggle.getAttribute("aria-pressed")).toBe("false");
  expect(useSettings.getState().settings.returnToStartOnStop).toBe(false);
});

test("the engine notice is shown while the engine is not audio", async () => {
  await openTrack();
  expect(bar().getByText("No audio engine in this build")).toBeTruthy();
});

test("a notice keeps its whole text in its title, for when the bar cuts it short", async () => {
  await openTrack();
  const notice = bar().getByTestId("transport-notice");
  expect(notice.title).toBe("No audio engine in this build");
});

test("the engine notice goes away with an audio engine", async () => {
  const mock = createMockTransport(() => 0);
  let seen: TransportState | null = null;
  let shown: TransportState | null = null;
  const audio: Transport = {
    ...mock,
    getState() {
      if (seen !== mock.getState() || !shown) {
        seen = mock.getState();
        shown = { ...seen, engine: "audio" };
      }
      return shown;
    },
  };
  await openApp(sampleProject(["/music/song.wav"]), new MemoryBackend(), audio);
  expect(bar().queryByText("No audio engine in this build")).toBeNull();
});

const ENGINE_OK: EngineStatus = {
  device: { name: "Speakers", channels: 2, sampleRate: 48000 },
  problem: null,
  mtc: { state: "off", message: null },
  artnet: { state: "off", message: null },
  virtualMidi: true,
  timecodeIn: { state: "off", rate: null, timecode: null, problem: null, otherTrackId: null },
};

class EngineBackend extends MemoryBackend {
  levels: EngineLevels[] = [];
  /** Sends the file's levels on a save, as the shell does. */
  shell = false;
  saves = 0;
  /** What the app hears the engine say, for a test that goes through the status store. */
  told: ((status: EngineStatus) => void) | null = null;
  override readonly audio: AudioPort = {
    devices: async () => [],
    midiPorts: async () => [],
    networkInterfaces: async () => [],
    // Never answers: the tests set the engine status themselves.
    status: () => new Promise<EngineStatus>(() => {}),
    onStatus: (handler) => {
      this.told = handler;
      return () => {
        this.told = null;
      };
    },
    onTransport: () => () => {},
    load: () => {},
    retime: () => {},
    play: () => {},
    pause: () => {},
    seek: () => {},
    setReturnToStart: () => {},
    setLevels: (levels) => {
      this.levels.push(levels);
    },
    setNext: () => {},
    inputDevices: async () => [],
    midiInputPorts: async () => [],
    stopChasing: () => {},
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

  override async saveSettings(settings: Settings): Promise<void> {
    this.saves += 1;
    const heard = this.shell ? shellLevels(await this.loadSettings(), settings) : null;
    await super.saveSettings(settings);
    if (heard) this.levels.push(heard);
  }
}

async function withEngine(status: EngineStatus = ENGINE_OK) {
  const backend = new EngineBackend();
  const playhead = createEngineTransport(backend.audio, () => 0);
  const app = await openTrack({}, backend, playhead);
  act(() => useEngineStatus.setState({ status }));
  backend.saves = 0;
  return { ...app, backend };
}

test("while the engine prepares the track, the button offers Pause and cancels the play", async () => {
  const { user, transport } = await withEngine();
  await user.click(bar().getByRole("button", { name: "Play" }));
  expect(transport.getState().status).toBe("starting");
  await user.click(bar().getByRole("button", { name: "Pause" }));
  expect(transport.getState().status).toBe("stopped");
  await user.keyboard(" ");
  expect(transport.getState().status).toBe("starting");
  await user.keyboard(" ");
  expect(transport.getState().status).toBe("stopped");
});

const volume = () => bar().getByRole("slider", { name: "Music volume" }) as HTMLInputElement;
const ltcLevel = () => bar().getByRole("slider", { name: "LTC level" }) as HTMLInputElement;
const muteLtc = () => bar().getByRole("button", { name: "Mute LTC" });

test("sends levels while dragging and saves once on release", async () => {
  const { backend } = await withEngine();
  const slider = volume();
  fireEvent.pointerDown(slider);
  for (const value of [-1, -3, -6, -9, -12]) fireEvent.change(slider, { target: { value } });
  expect(backend.levels).toHaveLength(5);
  expect(backend.levels.at(-1)).toEqual({ volumeDb: -12, ltcLevelDb: -18, ltcMuted: false });
  expect(backend.saves).toBe(0);
  expect(volume().value).toBe("-12");
  expect(bar().getByText("-12 dB")).toBeTruthy();
  fireEvent.pointerUp(slider);
  await waitFor(() => expect(backend.saves).toBe(1));
  expect(useSettings.getState().settings.audioOutput.volumeDb).toBe(-12);
  expect((await backend.loadSettings()).audioOutput.volumeDb).toBe(-12);
  // Leaving the slider afterwards saves nothing more: the value is already saved.
  fireEvent.blur(slider);
  await Promise.resolve();
  expect(backend.saves).toBe(1);

  // The LTC level is saved with the whole ltc section, mute included.
  fireEvent.change(ltcLevel(), { target: { value: -24 } });
  expect(backend.levels.at(-1)).toEqual({ volumeDb: -12, ltcLevelDb: -24, ltcMuted: false });
  fireEvent.keyUp(ltcLevel(), { key: "ArrowLeft" });
  await waitFor(() => expect(backend.saves).toBe(2));
  expect(useSettings.getState().settings.timecode.ltc).toEqual({ levelDb: -24, muted: false });
  expect(bar().getByText("-24 dB")).toBeTruthy();
});

test("shows Off at -60 dB", async () => {
  await withEngine();
  expect(bar().getByText("0 dB")).toBeTruthy();
  fireEvent.change(volume(), { target: { value: -60 } });
  expect(bar().getByText("Off")).toBeTruthy();
  fireEvent.change(volume(), { target: { value: -59 } });
  expect(bar().getByText("-59 dB")).toBeTruthy();
});

test("toggles LTC mute, saves it and tells the engine", async () => {
  const { backend, user } = await withEngine();
  expect(muteLtc().getAttribute("aria-pressed")).toBe("false");
  await user.click(muteLtc());
  await waitFor(() => expect(backend.saves).toBe(1));
  expect(useSettings.getState().settings.timecode.ltc).toEqual({ levelDb: -18, muted: true });
  expect(backend.levels.at(-1)).toEqual({ volumeDb: 0, ltcLevelDb: -18, ltcMuted: true });
  expect(muteLtc().getAttribute("aria-pressed")).toBe("true");
  await user.click(muteLtc());
  expect(backend.levels.at(-1)?.ltcMuted).toBe(false);
});

test("Mute LTC keeps a level OSC set and the file does not have yet", async () => {
  const { backend, user } = await withEngine();
  backend.shell = true;
  act(() => setVolumeFromOsc(128, backend));
  let from = backend.levels.length;
  await user.click(muteLtc());
  await waitFor(async () => expect((await backend.loadSettings()).timecode.ltc.muted).toBe(true));
  // One write: a first one with the old LTC would sound it again after the engine muted it.
  expect(backend.saves).toBe(1);
  const muted = { volumeDb: volumeFromOsc(128), ltcLevelDb: -18, ltcMuted: true };
  expect(backend.levels.slice(from)).toEqual([muted, muted]);

  act(() => setVolumeFromOsc(64, backend));
  fireEvent.change(ltcLevel(), { target: { value: -24 } });
  from = backend.levels.length;
  fireEvent.keyUp(ltcLevel(), { key: "ArrowLeft" });
  await waitFor(async () => expect((await backend.loadSettings()).timecode.ltc.levelDb).toBe(-24));
  expect(backend.saves).toBe(2);
  expect(backend.levels.slice(from)).toEqual([
    { volumeDb: volumeFromOsc(64), ltcLevelDb: -24, ltcMuted: true },
  ]);
});

test("disables the level controls without an engine", async () => {
  await openTrack();
  expect(volume().disabled).toBe(true);
  expect(ltcLevel().disabled).toBe(true);
  expect((muteLtc() as HTMLButtonElement).disabled).toBe(true);
  expect(bar().getByText("OUT")).toBeTruthy();
  expect(bar().getByText("LTC")).toBeTruthy();
});

test("explains a missing device, a lost device and an unplayable file", async () => {
  const problem = (code: NonNullable<EngineStatus["problem"]>["code"], device = false) => ({
    ...ENGINE_OK,
    device: device ? ENGINE_OK.device : null,
    problem: { code, message: `detail of ${code}` },
  });
  await withEngine(problem("noDevice"));
  const notice = () => bar().getByTestId("transport-notice");
  expect(notice().textContent).toBe("No audio device: playing silently");
  expect(notice().getAttribute("title")).toBe("detail of noDevice");
  act(() => useEngineStatus.setState({ status: problem("deviceOpen") }));
  expect(notice().textContent).toBe("Cannot open the audio device: playing silently");
  act(() => useEngineStatus.setState({ status: problem("deviceLost") }));
  expect(notice().textContent).toBe("Audio device disconnected: press Play once it is back");
  // An unplayable file is told even while a device is open.
  act(() => useEngineStatus.setState({ status: problem("media", true) }));
  expect(notice().textContent).toBe("Cannot play this track's audio file");
  expect(notice().getAttribute("title")).toBe("detail of media");
  act(() => useEngineStatus.setState({ status: problem("cache", true) }));
  expect(notice().textContent).toBe(
    "Some old music caches could not be removed: the cache may be over its limit",
  );
  act(() => useEngineStatus.setState({ status: ENGINE_OK }));
  expect(bar().queryByTestId("transport-notice")).toBeNull();
});

test("a track that cannot play says why on the bar, in a few words", async () => {
  const media = (message: string, reason?: MediaReason, limitSeconds?: number) => ({
    ...ENGINE_OK,
    problem: { code: "media" as const, message, reason, limitSeconds },
  });
  await withEngine(media("not enough disk space for the cache", "diskFull"));
  const notice = () => bar().getByTestId("transport-notice");
  const cases: [ReturnType<typeof media>, string][] = [
    [
      media("not enough disk space for the cache", "diskFull"),
      "Not enough disk space for this track's cache: free some space or clear the cache",
    ],
    [
      media("longer than 4 hours", "tooLong", 14_400),
      "This track is longer than 4 hours: Cuebo cannot play it",
    ],
    [
      media("longer than 90 minutes", "tooLong", 5_400),
      "This track is longer than 90 minutes: Cuebo cannot play it",
    ],
    [
      media("longer than 1 hour", "tooLong", 3_600),
      "This track is longer than 1 hour: Cuebo cannot play it",
    ],
    [
      media("longer than 61 seconds", "tooLong", 61),
      "This track is longer than 61 seconds: Cuebo cannot play it",
    ],
    [
      media("longer than 1 minute", "tooLong", 60),
      "This track is longer than 1 minute: Cuebo cannot play it",
    ],
    [
      media(
        "the file does not give its length and is longer than 1 second: save it again as FLAC",
        "noLength",
        1,
      ),
      "This file does not give its length and is longer than 1 second: save it again as FLAC",
    ],
    [
      media(
        "the file does not give its length and is longer than 90 minutes: save it again as FLAC",
        "noLength",
        5_400,
      ),
      "This file does not give its length and is longer than 90 minutes: save it again as FLAC",
    ],
    [
      media("the cache could not be read: unexpected end of file", "cacheRead"),
      "Cannot read this track's cache: clear the cache and load the track again",
    ],
    [
      media("the cache file is too large for the disk it is on", "cacheTooLarge"),
      "The cache's disk cannot hold a file this large (FAT32)",
    ],
    [
      media("no name is free for a temp file in the cache", "cacheWrite"),
      "Cannot write this track's cache: check that Cuebo may write to its data folder",
    ],
    [media("the file contains no audio", "noAudio"), "This track's file has no audio"],
    [
      media("the file is 44100 Hz but the track says 48000 Hz"),
      "Cannot play this track's audio file",
    ],
    // The words alone no longer say why: an engine without the code gets the plain notice.
    [media("longer than 4 hours"), "Cannot play this track's audio file"],
  ];
  for (const [status, said] of cases) {
    act(() => useEngineStatus.setState({ status }));
    expect(notice().textContent).toBe(said);
    expect(notice().getAttribute("title")).toBe(status.problem.message);
  }
});

test("says nothing about the device before the engine has reported", async () => {
  const backend = new EngineBackend();
  const playhead = createEngineTransport(backend.audio, () => 0);
  await openTrack({}, backend, playhead);
  act(() => useEngineStatus.setState({ status: null }));
  expect(playhead.getState().engine).toBe("none");
  expect(bar().queryByTestId("transport-notice")).toBeNull();
});

test("says nothing about the device before the engine's first status", async () => {
  const backend = new EngineBackend();
  const playhead = createEngineTransport(backend.audio, () => 0);
  await openTrack({}, backend, playhead);
  // The engine starts on its silent clock with no device and no problem while it opens one.
  act(() => useEngineStatus.setState({ status: { ...ENGINE_OK, device: null } }));
  expect(bar().queryByTestId("transport-notice")).toBeNull();
  act(() => useEngineStatus.setState({ status: ENGINE_OK }));
  expect(bar().queryByTestId("transport-notice")).toBeNull();
  // Losing the device: the moment between the device going and the problem coming says nothing.
  act(() => useEngineStatus.setState({ status: { ...ENGINE_OK, device: null } }));
  expect(bar().queryByTestId("transport-notice")).toBeNull();
  act(() =>
    useEngineStatus.setState({
      status: { ...ENGINE_OK, device: null, problem: { code: "deviceLost", message: "gone" } },
    }),
  );
  expect(bar().getByTestId("transport-notice").textContent).toBe(
    "Audio device disconnected: press Play once it is back",
  );
  act(() =>
    useEngineStatus.setState({
      status: { ...ENGINE_OK, device: null, problem: { code: "noDevice", message: "none" } },
    }),
  );
  expect(bar().getByTestId("transport-notice").textContent).toBe(
    "No audio device: playing silently",
  );
});

const lostSlot1 = (problem = true): EngineStatus => ({
  ...ENGINE_OK,
  device: null,
  problem: problem ? { code: "deviceLost", message: "the device went away" } : null,
  musicSlot: { state: "notConnected", wanted: "Speakers", lastChannels: 2 },
});

test("a lost slot 1 device: silent music while playing, press Play once back while stopped", async () => {
  const { transport } = await withEngine(lostSlot1());
  const notice = () => bar().getByTestId("transport-notice");
  expect(notice().textContent).toBe("Audio device disconnected: press Play once it is back");
  expect(notice().getAttribute("role")).toBe("alert");
  expect(notice().getAttribute("title")).toBe(
    "Audio device disconnected: press Play once it is back\nthe device went away",
  );
  act(() => transport.play());
  expect(transport.getState().status).not.toBe("stopped");
  expect(notice().textContent).toBe("Audio device disconnected: music is silent, timecode runs on");
  act(() => transport.pause());
  expect(notice().textContent).toBe("Audio device disconnected: press Play once it is back");
  // Waiting is enough to tell it, before the engine names a problem.
  act(() => useEngineStatus.setState({ status: lostSlot1(false) }));
  expect(notice().textContent).toBe("Audio device disconnected: press Play once it is back");
  act(() =>
    useEngineStatus.setState({
      status: {
        ...ENGINE_OK,
        musicSlot: { state: "running", wanted: "Speakers", lastChannels: 2 },
      },
    }),
  );
  expect(bar().queryByTestId("transport-notice")).toBeNull();
});

const GONE_LTC_PLAYING =
  "Audio device disconnected: music and the LTC on it are silent, the playhead and other timecode run on";
const GONE_LTC_STOPPED =
  "Audio device disconnected, and the LTC on it stopped: press Play once it is back";
const GONE = [
  "Audio device disconnected: press Play once it is back",
  "Audio device disconnected: music is silent, timecode runs on",
];

async function goneWith(
  audioOutput: Partial<Settings["audioOutput"]>,
  status: EngineStatus,
  lastOpen: string | null = null,
) {
  const { transport } = await withEngine(ENGINE_OK);
  await act(() => updateSection("audioOutput", audioOutput));
  act(() => useEngineStatus.setState({ status, lastOpen }));
  const notice = () => bar().getByTestId("transport-notice").textContent;
  const stopped = notice();
  act(() => transport.play());
  return [stopped, notice()];
}

// The engine holds slot 2 as on slot 1's device while slot 1 waits for it (#23).
const ON_SLOT_1: Partial<Settings["audioOutput"]> = {
  ltcSlots: [{ ...DEFAULT_LTC_SLOT, enabled: true, device: "Speakers" }, DEFAULT_LTC_SLOT],
};
const SAME_AS_MUSIC: EngineStatus = {
  ...lostSlot1(),
  ltcSlots: [
    { state: "sameAsMusic", device: null, lastChannels: null },
    { state: "off", device: null, lastChannels: null },
  ],
};

test("slot 1 lost with LTC on its own channels: the bar says that LTC stopped too", async () => {
  const told = await goneWith({ routes: { Speakers: ["left", "ltc"] } }, lostSlot1());
  expect(told).toEqual([GONE_LTC_STOPPED, GONE_LTC_PLAYING]);
});

test("slot 1 lost while slot 2 is on its device with LTC set there: the bar says it stopped", async () => {
  const told = await goneWith(
    { ...ON_SLOT_1, routes: { Speakers: ["ltc", "mono"] } },
    SAME_AS_MUSIC,
  );
  expect(told).toEqual([GONE_LTC_STOPPED, GONE_LTC_PLAYING]);
});

// Slot 2 there plays nothing of its own: no LTC was ever heard on the device.
test("slot 1 lost while slot 2 is on its device with no LTC set there: timecode runs on", async () => {
  expect(await goneWith(ON_SLOT_1, SAME_AS_MUSIC)).toEqual(GONE);
});

test("slot 1 lost with LTC saved past the channels its device had: timecode runs on", async () => {
  const told = await goneWith({ routes: { Speakers: ["left", "right", "ltc"] } }, lostSlot1());
  expect(told).toEqual(GONE);
});

test("slot 1 lost while slot 3 plays LTC on another device: timecode runs on", async () => {
  const told = await goneWith(
    {
      routes: { "Focusrite 2i2": ["ltc", "mute"] },
      ltcSlots: [DEFAULT_LTC_SLOT, { ...DEFAULT_LTC_SLOT, enabled: true, device: "Focusrite 2i2" }],
    },
    {
      ...lostSlot1(),
      ltcSlots: [
        { state: "off", device: null, lastChannels: null },
        {
          state: "running",
          device: { name: "Focusrite 2i2", channels: 2, sampleRate: 48000 },
          lastChannels: 2,
        },
      ],
    },
  );
  expect(told).toEqual(GONE);
});

test("System default lost with LTC on the device it had opened: the bar says that LTC stopped", async () => {
  const told = await goneWith(
    { routes: { Speakers: ["left", "ltc"] } },
    { ...lostSlot1(), musicSlot: { state: "noDevice", wanted: null, lastChannels: 2 } },
    "Speakers",
  );
  expect(told).toEqual([GONE_LTC_STOPPED, GONE_LTC_PLAYING]);
});

test("System default lost, then a device and System default chosen before any opens: still that LTC", async () => {
  const { backend, transport } = await withEngine(ENGINE_OK);
  await act(() => updateSection("audioOutput", { routes: { Speakers: ["left", "ltc"] } }));
  const tell = (status: EngineStatus) => act(() => backend.told?.(status));
  const waiting = (wanted: string | null): EngineStatus => ({
    ...lostSlot1(),
    musicSlot: { state: wanted ? "notConnected" : "noDevice", wanted, lastChannels: 2 },
  });
  tell({ ...ENGINE_OK, musicSlot: { state: "running", wanted: null, lastChannels: 2 } });
  tell(waiting(null));
  tell(waiting("Focusrite 2i2"));
  tell(waiting(null));
  act(() => transport.play());
  expect(bar().getByTestId("transport-notice").textContent).toBe(GONE_LTC_PLAYING);
});

test("slot 1 lost while playing on a listed device or on System default: timecode runs on", async () => {
  const runsOn = (musicSlot: EngineStatus["musicSlot"]): EngineStatus => ({
    ...ENGINE_OK,
    device: null,
    problem: { code: "deviceLost", message: "the device went away" },
    musicSlot,
  });
  const { transport } = await withEngine(ENGINE_OK);
  act(() => transport.play());
  const notice = () => bar().getByTestId("transport-notice");
  for (const musicSlot of [
    { state: "failed", wanted: "Speakers", lastChannels: 2 },
    { state: "failed", wanted: null, lastChannels: 2 },
    { state: "noDevice", wanted: null, lastChannels: 2 },
  ] as const) {
    act(() => useEngineStatus.setState({ status: runsOn(musicSlot) }));
    expect(notice().textContent).toBe(
      "Audio device disconnected: music is silent, timecode runs on",
    );
    expect(notice().getAttribute("role")).toBe("alert");
  }
  act(() =>
    useEngineStatus.setState({
      status: {
        ...ENGINE_OK,
        musicSlot: { state: "running", wanted: null, lastChannels: 2 },
      },
    }),
  );
  expect(bar().queryByTestId("transport-notice")).toBeNull();
});

test("slot 1 lost while stopped on a listed device or on System default: press Play once back", async () => {
  const stands = (musicSlot: EngineStatus["musicSlot"]): EngineStatus => ({
    ...ENGINE_OK,
    device: null,
    problem: { code: "deviceLost", message: "the device went away" },
    musicSlot,
  });
  const { transport } = await withEngine(ENGINE_OK);
  expect(transport.getState().status).toBe("stopped");
  const notice = () => bar().getByTestId("transport-notice");
  for (const musicSlot of [
    { state: "failed", wanted: "Speakers", lastChannels: 2 },
    { state: "failed", wanted: null, lastChannels: 2 },
    { state: "noDevice", wanted: null, lastChannels: 2 },
  ] as const) {
    act(() => useEngineStatus.setState({ status: stands(musicSlot) }));
    expect(notice().textContent).toBe("Audio device disconnected: press Play once it is back");
    expect(notice().getAttribute("role")).toBe("alert");
  }
  act(() =>
    useEngineStatus.setState({
      status: { ...ENGINE_OK, musicSlot: { state: "running", wanted: null, lastChannels: 2 } },
    }),
  );
  expect(bar().queryByTestId("transport-notice")).toBeNull();
});

test("slot 1 connecting while playing: still silent until it runs, beside the track's problem", async () => {
  const connecting = (problem: EngineStatus["problem"]): EngineStatus => ({
    ...ENGINE_OK,
    device: null,
    problem,
    musicSlot: { state: "connecting", wanted: "Speakers", lastChannels: 2 },
  });
  const { transport } = await withEngine(ENGINE_OK);
  act(() => transport.play());
  const notice = () => bar().getByTestId("transport-notice");
  for (const problem of [{ code: "deviceLost", message: "the device went away" } as const, null]) {
    act(() => useEngineStatus.setState({ status: connecting(problem) }));
    expect(notice().textContent).toBe(
      "Audio device disconnected: music is silent, timecode runs on",
    );
    expect(notice().getAttribute("role")).toBe("alert");
  }
  const media = { code: "media", message: "the drive went away" } as const;
  act(() => useEngineStatus.setState({ status: { ...connecting(media), mediaProblem: media } }));
  expect(notice().getAttribute("role")).toBe("alert");
  expect(bar().getByTestId("media-notice").textContent).toBe("Cannot play this track's audio file");
  act(() =>
    useEngineStatus.setState({
      status: {
        ...ENGINE_OK,
        musicSlot: { state: "running", wanted: "Speakers", lastChannels: 2 },
      },
    }),
  );
  expect(bar().queryByTestId("transport-notice")).toBeNull();
});

test("a track that cannot play is told beside a lost device", async () => {
  await withEngine({
    ...lostSlot1(),
    mediaProblem: { code: "media", message: "no room for the cache", reason: "diskFull" },
  });
  expect(bar().getByTestId("transport-notice").textContent).toBe(
    "Audio device disconnected: press Play once it is back",
  );
  const media = bar().getByTestId("media-notice");
  expect(media.textContent).toBe(
    "Not enough disk space for this track's cache: free some space or clear the cache",
  );
  expect(media.getAttribute("title")).toBe("no room for the cache");
  // Told once: the engine's only problem is the track's.
  act(() =>
    useEngineStatus.setState({
      status: {
        ...ENGINE_OK,
        problem: { code: "media", message: "the drive went away" },
        mediaProblem: { code: "media", message: "the drive went away" },
      },
    }),
  );
  expect(bar().getByTestId("transport-notice").textContent).toBe(
    "Cannot play this track's audio file",
  );
  expect(bar().queryByTestId("media-notice")).toBeNull();
  // Lost with no device problem: the bar's first notice is the device's, so the track's is told beside it.
  act(() =>
    useEngineStatus.setState({
      status: {
        ...lostSlot1(false),
        problem: { code: "media", message: "the drive went away" },
        mediaProblem: { code: "media", message: "the drive went away" },
      },
    }),
  );
  expect(bar().getByTestId("transport-notice").textContent).toBe(
    "Audio device disconnected: press Play once it is back",
  );
  expect(bar().getByTestId("media-notice").textContent).toBe("Cannot play this track's audio file");
});

test("a cache problem is told beside the device's or the track's, and only once", async () => {
  const cache = { code: "cache" as const, message: "could not remove 1 file" };
  const cacheText = "Some old music caches could not be removed: the cache may be over its limit";
  await withEngine({ ...lostSlot1(), cacheProblem: cache });
  expect(bar().getByTestId("transport-notice").textContent).toBe(
    "Audio device disconnected: press Play once it is back",
  );
  const told = bar().getByTestId("cache-notice");
  expect(told.textContent).toBe(cacheText);
  expect(told.getAttribute("title")).toBe("could not remove 1 file");
  const media = { code: "media" as const, message: "the drive went away" };
  act(() =>
    useEngineStatus.setState({
      status: { ...ENGINE_OK, problem: media, mediaProblem: media, cacheProblem: cache },
    }),
  );
  expect(bar().getByTestId("transport-notice").textContent).toBe(
    "Cannot play this track's audio file",
  );
  expect(bar().getByTestId("cache-notice").textContent).toBe(cacheText);
  act(() =>
    useEngineStatus.setState({ status: { ...ENGINE_OK, problem: cache, cacheProblem: cache } }),
  );
  expect(bar().getByTestId("transport-notice").textContent).toBe(cacheText);
  expect(bar().queryByTestId("cache-notice")).toBeNull();
  act(() =>
    useEngineStatus.setState({
      status: { ...lostSlot1(false), problem: cache, cacheProblem: cache },
    }),
  );
  expect(bar().getByTestId("transport-notice").textContent).toBe(
    "Audio device disconnected: press Play once it is back",
  );
  expect(bar().getByTestId("cache-notice").textContent).toBe(cacheText);
});

test("Show Mode does not hide the lost slot 1 notice", async () => {
  const { transport } = await withEngine(lostSlot1());
  await act(() => setShowMode(true));
  const notice = () => bar().getByTestId("transport-notice");
  expect(notice().textContent).toBe("Audio device disconnected: press Play once it is back");
  act(() => transport.play());
  expect(notice().textContent).toBe("Audio device disconnected: music is silent, timecode runs on");
  act(() => transport.pause());
  await act(() => setShowMode(false));
});

test("slot 1 failing to open or having no device keeps the notices it has today", async () => {
  const slot = (state: "failed" | "noDevice", code: "deviceOpen" | "noDevice"): EngineStatus => ({
    ...ENGINE_OK,
    device: null,
    problem: { code, message: code },
    musicSlot: { state, wanted: null, lastChannels: null },
  });
  await withEngine(slot("failed", "deviceOpen"));
  const notice = () => bar().getByTestId("transport-notice");
  expect(notice().textContent).toBe("Cannot open the audio device: playing silently");
  act(() => useEngineStatus.setState({ status: slot("noDevice", "noDevice") }));
  expect(notice().textContent).toBe("No audio device: playing silently");
});

test("keeps the no-engine notice for the mock transport", async () => {
  await openTrack();
  expect(bar().getByTestId("transport-notice").textContent).toBe("No audio engine in this build");
});

test("a track without audio loads with no length and cannot play", async () => {
  const doc = sampleProject([null]);
  const { services, user } = await openApp(doc);
  await waitFor(() => expect(services.transport.getState().trackId).toBe(doc.tracks[0]?.id));
  expect(bar().getByTestId("remaining").textContent).toBe("0:00");
  expect((bar().getByRole("button", { name: "Play" }) as HTMLButtonElement).disabled).toBe(true);
  await user.keyboard(" ");
  expect(services.transport.getState().status).toBe("stopped");
});

test("project and editing shortcuts reach their commands, and rest while a dialog is open", async () => {
  const backend = new MemoryBackend();
  const { user, transport } = await openTrack({}, backend);
  act(() =>
    useDocument
      .getState()
      .renameTrack(useDocument.getState().document.tracks[0]?.id ?? "", "Intro"),
  );
  await user.keyboard("{Control>}z{/Control}");
  expect(useDocument.getState().document.tracks[0]?.name).toBe("song");
  await user.keyboard("{Control>}{Shift>}Z{/Shift}{/Control}");
  expect(useDocument.getState().document.tracks[0]?.name).toBe("Intro");
  await user.keyboard("{Control>}z{/Control}{Control>}y{/Control}");
  expect(useDocument.getState().document.tracks[0]?.name).toBe("Intro");
  expect(useDocument.getState().dirty).toBe(true);
  await user.keyboard("{Control>}s{/Control}");
  await waitFor(() => expect(useDocument.getState().dirty).toBe(false));

  await user.keyboard("{Control>}e{/Control}");
  const dialog = await screen.findByRole("dialog");
  expect(within(dialog).getByText("Edit Track")).toBeTruthy();
  await user.keyboard("{Control>}n{/Control}");
  expect(within(screen.getByRole("dialog")).getByText("Edit Track")).toBeTruthy();
  (document.activeElement as HTMLElement).blur();
  await user.keyboard(" ");
  expect(transport.getState().status).toBe("stopped");
  await user.keyboard("{Escape}");
  await user.keyboard("{Control>}n{/Control}");
  expect(within(await screen.findByRole("dialog")).getByText("New Track")).toBeTruthy();
});

test("the Settings button and Mod+, ask for the settings", async () => {
  const { user } = await openTrack();
  await user.click(bar().getByRole("button", { name: "Settings" }));
  expect(useUi.getState().settingsOpen).toBe(true);
  act(() => useUi.setState({ settingsOpen: false }));
  await user.keyboard("{Control>},{/Control}");
  expect(useUi.getState().settingsOpen).toBe(true);
});

test("Go to End puts the playhead on the end of the track", async () => {
  const { user, position } = await openTrack();
  await user.click(bar().getByRole("button", { name: "Go to end" }));
  // Where playback stops, so Play from there starts the track again.
  expect(position()).toBe(2880000);
});

test("the loop button, [ ] \\ and . reach the loop and the end of the track", async () => {
  const { user, transport, position } = await openTrack();
  const id = transport.getState().trackId ?? "";
  const button = bar().getByRole("button", { name: "A–B loop" });
  expect(button.getAttribute("aria-pressed")).toBe("false");
  act(() => transport.seek(48000));
  // "[" is user-event's own bracket: doubled, it is the key.
  await user.keyboard("[[");
  act(() => transport.seek(96000));
  await user.keyboard("]");
  expect(loopFor(id)).toEqual({ a: 1, b: 2, on: false });
  await user.keyboard("\\");
  expect(button.getAttribute("aria-pressed")).toBe("true");
  await user.click(button);
  expect(button.getAttribute("aria-pressed")).toBe("false");
  await user.keyboard(".");
  expect(position()).toBe(2880000);
  await user.click(button);
  await act(() => setShowMode(true));
  expect(button.getAttribute("aria-pressed")).toBe("false");
  expect((button as HTMLButtonElement).disabled).toBe(true);
  await act(() => setShowMode(false));
});

test("with an engine, the loop button is pressed only once the engine plays the loop", async () => {
  const { user, transport } = await openTrack();
  const id = transport.getState().trackId ?? "";
  const button = bar().getByRole("button", { name: "A–B loop" });
  act(() => useLoops.setState({ engine: true }));
  await user.keyboard("\\");
  expect(loopFor(id).on).toBe(true);
  expect(button.getAttribute("aria-pressed")).toBe("false");
  act(() => useLoops.setState({ heard: { trackId: id, startSeconds: 0, endSeconds: 60 } }));
  expect(button.getAttribute("aria-pressed")).toBe("true");
  act(() => useLoops.setState({ heard: null }));
  expect(button.getAttribute("aria-pressed")).toBe("false");
  act(() => useLoops.setState({ engine: false }));
});

async function twoTracks(skipToStart: boolean) {
  const backend = new MemoryBackend();
  backend.seedMedia("/music/long.wav", silence(48000, 60));
  backend.seedMedia("/music/short.wav", silence(44100, 5));
  const doc = sampleProject(["/music/long.wav", "/music/short.wav", "/music/other.wav"]);
  const [, second] = doc.tracks;
  if (second) second.preRollSeconds = 2;
  const app = await openApp(doc, backend);
  const { transport } = app.services;
  await waitFor(() => expect(transport.getState().sampleRate).toBe(48000));
  await act(() => updateSection("tracks", { skipToStartOnChange: skipToStart }));
  const select = async (index: number) => {
    const id = doc.tracks[index]?.id ?? null;
    act(() => useDocument.getState().selectTrack(id));
    await waitFor(() => expect(transport.getState().trackId).toBe(id));
  };
  return { transport, doc, select };
}

test("with go-to-start off, changing track keeps the time position", async () => {
  const { transport, select } = await twoTracks(false);
  act(() => transport.seek(12 * 48000 + 700));
  await select(2);
  // 12 s and 700 samples, put on the nearest frame of the 48 kHz, 30 fps track.
  await waitFor(() => expect(transport.getState().positionSamples).toBe(12 * 48000));
  await select(1);
  // The 5 s track ends sooner: the playhead stops at its end.
  await waitFor(() => expect(transport.getState().sampleRate).toBe(44100));
  await waitFor(() => expect(transport.getState().positionSamples).toBe(5 * 44100));
});

test("with go-to-start on, changing track goes to the start of the pre-roll", async () => {
  const { transport, select } = await twoTracks(true);
  act(() => transport.seek(12 * 48000));
  await select(1);
  await waitFor(() => expect(transport.getState().sampleRate).toBe(44100));
  expect(transport.getState().positionSamples).toBe(-2 * 44100);
});

test("editing a track's pre-roll still puts the playhead at the start", async () => {
  const { transport, doc } = await twoTracks(false);
  act(() => transport.seek(12 * 48000));
  const id = doc.tracks[0]?.id ?? "";
  act(() =>
    useDocument
      .getState()
      .setTrackTiming(id, { frameRate: "30", offsetFrames: 0, preRollSeconds: 3 }),
  );
  await waitFor(() => expect(transport.getState().positionSamples).toBe(-3 * 48000));
});

test("the transport bar shows show mode", async () => {
  const { user } = await openTrack();
  const button = bar().getByRole("button", { name: "Show Mode" });
  expect(button.getAttribute("aria-pressed")).toBe("false");
  expect(bar().queryByTestId("show-mode-label")).toBeNull();
  await user.click(button);
  expect(button.getAttribute("aria-pressed")).toBe("true");
  expect(bar().getByTestId("show-mode-label").textContent).toBe("Show Mode");
  await user.click(button);
  expect(button.getAttribute("aria-pressed")).toBe("false");
  expect(bar().queryByTestId("show-mode-label")).toBeNull();
});

test("turning show mode off while playing asks first", async () => {
  const { user, transport } = await openTrack();
  await user.click(bar().getByRole("button", { name: "Show Mode" }));
  await user.click(bar().getByRole("button", { name: "Play" }));
  await waitFor(() => expect(["playing", "starting"]).toContain(transport.getState().status));
  await user.click(bar().getByRole("button", { name: "Show Mode" }));
  expect(await screen.findByText("Turn off Show Mode while playing?")).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  expect(bar().getByTestId("show-mode-label")).toBeTruthy();
  await user.click(bar().getByRole("button", { name: "Show Mode" }));
  await user.click(await screen.findByRole("button", { name: "Turn Off" }));
  await waitFor(() => expect(bar().queryByTestId("show-mode-label")).toBeNull());
  await act(() => setShowMode(false));
});

test("playing, seeking and the position slider still work in show mode", async () => {
  const { user, transport, position } = await openTrack();
  await user.click(bar().getByRole("button", { name: "Show Mode" }));
  act(() => transport.seek(48000));
  expect(position()).toBe(48000);
  await user.click(bar().getByRole("button", { name: "Go to start" }));
  expect(position()).toBe(0);
  const slider = bar().getByRole("slider", { name: "Position" });
  fireEvent.change(slider, { target: { value: "96000" } });
  expect(position()).toBe(96000);
  expect(useDocument.getState().dirty).toBe(false);
});

test("on the OUT and LTC sliders the arrow keys move the slider, not the playhead", async () => {
  const { user, position, transport } = await withEngine();
  act(() => transport.seek(48_000));
  const before = position();
  for (const slider of [volume(), ltcLevel()]) {
    act(() => slider.focus());
    for (const key of ["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "Home", "End"]) {
      // Not prevented: the browser moves the slider.
      expect(fireEvent.keyDown(slider, { key }), key).toBe(true);
    }
    await user.keyboard("{ArrowLeft}{ArrowDown}");
    expect(fireEvent.keyDown(slider, { key: "PageUp" })).toBe(true);
    expect(position()).toBe(before);
  }
  // Away from the sliders the arrows are the transport's again.
  act(() => ltcLevel().blur());
  await user.keyboard("{ArrowRight}");
  expect(position()).toBeGreaterThan(before);
});

test("on a slider Shift and Mod with an arrow still nudge the playhead, and Space still plays", async () => {
  const { user, position, transport } = await withEngine();
  act(() => transport.seek(480_000));
  act(() => volume().focus());
  await user.keyboard("{Control>}{ArrowLeft}{/Control}");
  expect(position()).toBe(240_000);
  await user.keyboard("{Shift>}{ArrowLeft}{/Shift}");
  expect(position()).toBeLessThan(240_000);
  await user.keyboard(" ");
  expect(["starting", "playing"]).toContain(transport.getState().status);
});

test("the arrows on the position bar still step the playhead by a frame", async () => {
  const { user, position, transport } = await withEngine();
  act(() => transport.seek(48_000));
  act(() => bar().getByRole("slider", { name: "Position" }).focus());
  await user.keyboard("{ArrowRight}");
  expect(position()).toBe(48_000 + 1_600);
});

test("the bar's meter names slot 1's channels from the routing of the name chosen", async () => {
  await withEngine({
    ...ENGINE_OK,
    device: { name: "USB Audio", channels: 3, sampleRate: 48000 },
    musicSlot: { state: "running", wanted: "USB Audio (id1)", lastChannels: 3 },
  });
  await act(() => updateSection("audioOutput", { routes: { "USB Audio (id1)": ["ltc", "mono"] } }));
  const strip = within(bar().getByTestId("meter-slot-1"));
  expect(strip.getAllByRole("meter").map((meter) => meter.getAttribute("aria-label"))).toEqual([
    "Channel 1, LTC",
    "Channel 2, Mono",
    "Channel 3, Mute",
  ]);
});

const MTC_FAILED = "MTC not sent: see Settings > Timecode";
const mtcFailed: EngineStatus = {
  ...ENGINE_OK,
  mtc: { state: "failed", message: "sending non-sysex message failed" },
};

test("the bar says MTC is not being sent while it fails, and only then", async () => {
  await withEngine();
  const notice = () => bar().queryByTestId("output-notice");
  for (const state of ["off", "running"] as const) {
    act(() =>
      useEngineStatus.setState({ status: { ...ENGINE_OK, mtc: { state, message: null } } }),
    );
    expect(notice()).toBeNull();
  }
  act(() => useEngineStatus.setState({ status: mtcFailed }));
  expect(notice()?.textContent).toBe(MTC_FAILED);
  expect(notice()?.getAttribute("title")).toBe(`${MTC_FAILED}\nsending non-sysex message failed`);
  expect(notice()?.getAttribute("role")).toBe("alert");
  act(() => useEngineStatus.setState({ status: ENGINE_OK }));
  expect(notice()).toBeNull();
});

test("the bar says Art-Net is not being sent, alone or in one alert with MTC", async () => {
  await withEngine({ ...ENGINE_OK, artnet: { state: "failed", message: "no such interface" } });
  const notice = () => bar().getByTestId("output-notice");
  const alone = "Art-Net not sent: see Settings > Timecode";
  expect(notice().textContent).toBe(alone);
  expect(notice().getAttribute("title")).toBe(`${alone}\nno such interface`);
  expect(notice().getAttribute("role")).toBe("alert");

  act(() =>
    useEngineStatus.setState({
      status: { ...mtcFailed, artnet: { state: "failed", message: "no such interface" } },
    }),
  );
  const both = "MTC, Art-Net not sent: see Settings > Timecode";
  expect(notice().textContent).toBe(both);
  expect(notice().getAttribute("title")).toBe(
    `${both}\nMTC: sending non-sysex message failed\nArt-Net: no such interface`,
  );

  act(() => useEngineStatus.setState({ status: mtcFailed }));
  expect(notice().textContent).toBe(MTC_FAILED);
});

test("a failed MTC is told beside a lost audio device", async () => {
  await withEngine({
    ...mtcFailed,
    device: null,
    problem: { code: "deviceLost", message: "the device went away" },
  });
  const device = bar().getByTestId("transport-notice");
  const text = "Audio device disconnected: press Play once it is back";
  expect(device.textContent).toBe(text);
  expect(device.getAttribute("title")).toBe(`${text}\nthe device went away`);
  expect(bar().getByTestId("output-notice").textContent).toBe(MTC_FAILED);
});
