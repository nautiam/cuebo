import { expect, test, vi } from "vitest";
import { shownTypes } from "../document/cueQueries";
import { readFixture } from "../test/fixtures";
import { MemoryAudio, MemoryBackend } from "./memory";
import {
  type AudioExportRequest,
  DEFAULT_SETTINGS,
  type EngineTrack,
  type EngineTransportState,
  type ProjectDocument,
  type SlotLevels,
} from "./port";

const doc: ProjectDocument = {
  tracks: [
    {
      id: "t1",
      name: "Mở màn",
      color: "#4C8DFF",
      media: {
        main: {
          relativePath: null,
          absolutePath: "/show/a.wav",
          offsetSeconds: 0,
          hidden: false,
          gainDb: 0,
          muted: false,
        },
        aux1: null,
        aux2: null,
      },
      frameRate: "30",
      offsetFrames: 0,
      ltcChannels: [],
      preRollSeconds: 0,
      endOfTrack: null,
      hiddenCueTypes: [],
    },
  ],
  cueTypes: [],
  cues: [],
  cueTypeVisibility: "perTrack",
};

test("a saved project opens with the same document", async () => {
  const backend = new MemoryBackend();
  await backend.saveProject("/show/a.cuebo", doc);
  const opened = await backend.openProject("/show/a.cuebo");
  expect(opened.path).toBe("/show/a.cuebo");
  expect(opened.project).toEqual(doc);
  expect(opened.project).not.toBe(doc);
  expect(opened.media).toEqual([{ trackId: "t1", slot: "main", resolvedPath: "/show/a.wav" }]);
});

test("opening an unknown path rejects with code io", async () => {
  await expect(new MemoryBackend().openProject("/nope.cuebo")).rejects.toMatchObject({
    code: "io",
  });
});

test("media marked missing does not resolve", async () => {
  const backend = new MemoryBackend();
  backend.seedProject("/show/a.cuebo", doc);
  backend.markMediaMissing("/show/a.wav");
  const opened = await backend.openProject("/show/a.cuebo");
  expect(opened.media[0]?.resolvedPath).toBeNull();
});

test("unseeded media yields a deterministic synthetic waveform", async () => {
  const backend = new MemoryBackend();
  const first = await backend.analyzeMedia("/show/a.wav");
  const again = await backend.analyzeMedia("/show/a.wav");
  const other = await backend.analyzeMedia("/show/b.wav");
  expect(first.sampleRate).toBe(48000);
  expect(first.channels).toBe(2);
  expect(first.frames).toBe(48000 * 60);
  expect(first.min.length).toBe(Math.ceil(first.frames / first.framesPerBucket));
  expect(first.max.length).toBe(first.min.length);
  expect(Array.from(again.max)).toEqual(Array.from(first.max));
  expect(Array.from(other.max)).not.toEqual(Array.from(first.max));
});

test("seeded media returns its analysis or its error", async () => {
  const backend = new MemoryBackend();
  backend.seedMedia("/bad.wav", { code: "unsupportedMedia", message: "not audio" });
  await expect(backend.analyzeMedia("/bad.wav")).rejects.toMatchObject({
    code: "unsupportedMedia",
  });
});

test("a video without sound has no audio, like in the shell", async () => {
  await expect(new MemoryBackend().analyzeMedia("/show/intro.mp4")).rejects.toMatchObject({
    code: "noAudio",
  });
});

test("settings start at the defaults and keep what was saved", async () => {
  const backend = new MemoryBackend();
  expect(await backend.loadSettings()).toEqual(DEFAULT_SETTINGS);
  await backend.saveSettings({ ...DEFAULT_SETTINGS, language: "vi" });
  expect((await backend.loadSettings()).language).toBe("vi");
});

test("pickers return what was queued, then nothing", async () => {
  const backend = new MemoryBackend();
  backend.queuePick("/show/a.cuebo");
  expect(await backend.pickProjectToOpen()).toBe("/show/a.cuebo");
  expect(await backend.pickProjectToOpen()).toBeNull();
  expect(await backend.pickMediaFiles()).toEqual([]);
});

test("dropped files reach the handler until it unsubscribes", () => {
  const backend = new MemoryBackend();
  const seen: string[][] = [];
  const off = backend.onFilesDropped((paths) => seen.push(paths));
  backend.dropFiles(["/a.wav"]);
  off();
  backend.dropFiles(["/b.wav"]);
  expect(seen).toEqual([["/a.wav"]]);
});

test("a close request is allowed only if every handler agrees", async () => {
  const backend = new MemoryBackend();
  expect(await backend.requestClose()).toBe(true);
  backend.onCloseRequested(async () => false);
  expect(await backend.requestClose()).toBe(false);
});

test("fileName handles / and \\ separators", () => {
  const backend = new MemoryBackend();
  expect(backend.fileName("C:\\a\\b.wav")).toBe("b.wav");
  expect(backend.fileName("/a/b c.wav")).toBe("b c.wav");
  expect(backend.fileName("plain.wav")).toBe("plain.wav");
});

test("template names follow the same rules as the desktop shell", async () => {
  const backend = new MemoryBackend();
  for (const name of ["Tour 2027", "Đèn chính"]) {
    await backend.saveTemplate(name, [], "create");
  }
  expect(await backend.listTemplates()).toEqual(["Tour 2027", "Đèn chính"]);
  const refused = ["", "  ", ".", "..", "a/b", "a\\b", "a:b", "a*b", "a?b", 'a"b', "a<b", "a>b"];
  refused.push("a|b", "a\nb", "a.", " a", "CON", "com1", "LPT9", "x".repeat(81));
  for (const name of refused) {
    await expect(backend.saveTemplate(name, [], "create")).rejects.toMatchObject({
      code: "invalidName",
    });
  }
  await expect(backend.saveTemplate("Tour 2027", [], "create")).rejects.toMatchObject({
    code: "exists",
  });
});

test("MemoryBackend keeps written tables and can be seeded with one", async () => {
  const backend = new MemoryBackend();
  const table = { delimiter: "semicolon" as const, rows: [["a", "b"], ["1"]] };
  backend.seedTable("/in/cues.csv", table);
  expect(await backend.readTable("/in/cues.csv")).toEqual(table);
  await expect(backend.readTable("/in/none.csv")).rejects.toMatchObject({ code: "notFound" });
  backend.seedTable("/in/big.csv", { code: "tooLarge", message: "the table is too large" });
  await expect(backend.readTable("/in/big.csv")).rejects.toMatchObject({ code: "tooLarge" });

  const out = { delimiter: "comma" as const, rows: [["x"]] };
  await backend.writeTable("/out/a.csv", out, "create");
  expect(backend.writtenTable("/out/a.csv")).toEqual(out);
  await expect(backend.writeTable("/out/a.csv", out, "create")).rejects.toMatchObject({
    code: "exists",
  });
  await expect(
    backend.writeTable("/out/b.csv", { ...out, delimiter: "semicolon" }, "replace"),
  ).rejects.toMatchObject({ code: "io" });
  backend.queuePick("/out");
  expect(await backend.pickFolder()).toBe("/out");
  backend.queuePick("/in/cues.csv");
  expect(await backend.pickTableToImport()).toBe("/in/cues.csv");
  backend.queuePick("/out/c.tab");
  expect(await backend.pickTableSavePath("c.tab", "tab")).toBe("/out/c.tab");
});

test("memory backend has no audio port", () => {
  expect(new MemoryBackend().audio).toBeNull();
});

const exportRequest: AudioExportRequest = {
  track: {
    id: "t1",
    mediaPath: "/show/a.wav",
    sampleRate: 48000,
    frames: 96000,
    preRollSamples: 48000,
    frameRate: "30",
    offsetFrames: 0,
    ltcChannels: [],
    mainGainDb: 0,
    aux: [null, null],
  },
  layout: "ltcOnly",
  ltcLevelDbfs: -18,
  outPath: "/out/a LTC.wav",
  overwrite: true,
};

test("an audio export reports progress a few times and then finishes", async () => {
  const backend = new MemoryBackend();
  const seen: number[] = [];
  const done = await backend.exportAudio(exportRequest, (fraction) => seen.push(fraction));
  expect(done).toEqual({ outPath: "/out/a LTC.wav", sampleRate: 48000, samples: 144000 });
  expect(seen.length).toBeGreaterThan(2);
  expect(seen.at(-1)).toBe(1);
  expect(seen).toEqual([...seen].sort((a, b) => a - b));
  expect(backend.exports()).toEqual([exportRequest]);
});

test("an audio export can be cancelled, and only one runs at a time", async () => {
  const backend = new MemoryBackend();
  const release = backend.holdExports();
  const first = backend.exportAudio(exportRequest, () => {});
  const failed = first.catch((error) => error);
  await expect(backend.exportAudio(exportRequest, () => {})).rejects.toMatchObject({
    code: "busy",
  });
  await backend.cancelAudioExport();
  release();
  expect(await failed).toMatchObject({ code: "cancelled" });
  // The next one runs again.
  await expect(backend.exportAudio(exportRequest, () => {})).resolves.toBeTruthy();
});

test("an audio export that may not replace a file fails with exists and keeps the file", async () => {
  const backend = new MemoryBackend();
  backend.seedAudioFile("/out/a LTC.wav");
  await expect(
    backend.exportAudio({ ...exportRequest, overwrite: false }, () => {}),
  ).rejects.toMatchObject({ code: "exists" });
  expect(backend.hasAudioFile("/out/a LTC.wav")).toBe(true);
  expect(backend.exports()).toEqual([]);
  await expect(backend.exportAudio(exportRequest, () => {})).resolves.toBeTruthy();
});

test("an audio export past 4 GB is refused, as the engine refuses it", async () => {
  const backend = new MemoryBackend();
  // 192 kHz stereo for 63 minutes.
  const track = { ...exportRequest.track, sampleRate: 192000, frames: 192000 * 63 * 60 };
  const large = { ...exportRequest, track, layout: "ltcLeft" } as const;
  await expect(backend.exportAudio(large, () => {})).rejects.toMatchObject({ code: "tooLarge" });
  expect(backend.exports()).toEqual([]);
  // The same length as one LTC channel fits.
  await expect(
    backend.exportAudio({ ...large, layout: "ltcOnly" }, () => {}),
  ).resolves.toBeTruthy();
});

test("an audio export held after 1 cannot be cancelled", async () => {
  const backend = new MemoryBackend();
  const release = backend.holdExportsAtEnd();
  const seen: number[] = [];
  const running = backend.exportAudio(exportRequest, (fraction) => seen.push(fraction));
  await vi.waitFor(() => expect(seen.at(-1)).toBe(1));
  await backend.cancelAudioExport();
  release();
  await expect(running).resolves.toMatchObject({ outPath: "/out/a LTC.wav" });
});

test("unseeded media has no LTC, and a seeded hint or report comes back by path", async () => {
  const backend = new MemoryBackend();
  expect((await backend.analyzeMedia("/m/a.wav")).ltcHint).toBeNull();
  expect(await backend.scanLtc("/m/a.wav")).toMatchObject({ found: [], complete: false });

  const hint = { channel: 1, frame: 90_000, rate: "25" as const, measuredFps: 25 };
  backend.seedLtcHint("/m/a.wav", hint);
  expect((await backend.analyzeMedia("/m/a.wav")).ltcHint).toEqual(hint);
  // With channels left out the engine does not look, so there is no hint.
  expect((await backend.analyzeMedia("/m/a.wav", [1])).ltcHint).toBeNull();
  expect((await backend.analyzeMedia("/m/b.wav")).ltcHint).toBeNull();

  const report = { sampleRate: 48000, channels: 2, complete: true, found: [] };
  backend.seedLtcReport("/m/a.wav", report);
  expect(await backend.scanLtc("/m/a.wav")).toEqual(report);
  expect(backend.analyses()).toEqual([
    ["/m/a.wav", []],
    ["/m/a.wav", []],
    ["/m/a.wav", [1]],
    ["/m/b.wav", []],
  ]);
});

test("a project without ltcChannels opens with none, and what is saved comes back", async () => {
  const backend = new MemoryBackend();
  const [track] = doc.tracks;
  const old = {
    ...doc,
    tracks: [{ ...track, ltcChannels: undefined }],
  } as unknown as ProjectDocument;
  backend.seedProject("/show/old.cuebo", old);
  expect((await backend.openProject("/show/old.cuebo")).project.tracks[0]?.ltcChannels).toEqual([]);

  const striped = { ...doc, tracks: [{ ...doc.tracks[0], ltcChannels: [1] }] } as ProjectDocument;
  await backend.saveProject("/show/new.cuebo", striped);
  expect((await backend.openProject("/show/new.cuebo")).project.tracks[0]?.ltcChannels).toEqual([
    1,
  ]);
});

test("MemoryAudio moves one LTC slot and tells the interface, leaving the other as it was", async () => {
  const audio = new MemoryAudio();
  const heard: unknown[] = [];
  audio.onStatus((status) => heard.push(status.ltcSlots));
  // An engine without LTC slots says none.
  expect((await audio.status()).ltcSlots).toBeUndefined();
  audio.setLtcSlotState(1, { state: "lost", lastChannels: 4 });
  const device = { name: "Scarlett", channels: 4, sampleRate: 48000 };
  audio.setLtcSlotState(0, { state: "running", device });
  expect((await audio.status()).ltcSlots).toEqual([
    { state: "running", device, lastChannels: null },
    { state: "lost", device: null, lastChannels: 4 },
  ]);
  expect(heard).toHaveLength(2);
  audio.setLtcSlotState(0, { state: "off", device: null });
  expect((await audio.status()).ltcSlots?.[1]?.state).toBe("lost");
});

test("MemoryAudio sends made-up levels 30 times a second while watched, and stops when told", async () => {
  vi.useFakeTimers();
  try {
    const audio = new MemoryAudio();
    const heard: SlotLevels[][] = [];
    audio.onMeters((slots) => heard.push(slots));
    await audio.watchMeters(true);
    // Watched twice is still one stream.
    await audio.watchMeters(true);
    vi.advanceTimersByTime(1000);
    expect(heard.length).toBeGreaterThanOrEqual(29);
    expect(heard.length).toBeLessThanOrEqual(31);
    // Stopped: nothing plays, and there is no device behind it.
    expect(heard.at(-1)).toEqual([{ slot: 1, live: false, peaks: [0, 0] }]);
    audio.play(1);
    vi.advanceTimersByTime(40);
    expect(heard.at(-1)).toEqual([{ slot: 1, live: false, peaks: [0.5, 0.5] }]);
    // An LTC slot that runs is there too, with LTC on it.
    const device = { name: "Scarlett", channels: 4, sampleRate: 48000 };
    audio.setLtcSlotState(0, { state: "running", device });
    vi.advanceTimersByTime(40);
    expect(heard.at(-1)?.[1]).toEqual({ slot: 2, live: false, peaks: [0.25, 0.25, 0.25, 0.25] });
    audio.pause(2);
    vi.advanceTimersByTime(40);
    expect(heard.at(-1)?.[0]?.peaks).toEqual([0, 0]);
    // The test sets them by hand, until it gives them back.
    const set: SlotLevels[] = [{ slot: 1, live: true, peaks: [1, 0.1, 0] }];
    audio.setMeterLevels(set);
    vi.advanceTimersByTime(40);
    expect(heard.at(-1)).toEqual(set);
    audio.setMeterLevels(null);
    vi.advanceTimersByTime(40);
    expect(heard.at(-1)?.[0]?.live).toBe(false);
    await audio.watchMeters(false);
    const count = heard.length;
    vi.advanceTimersByTime(1000);
    expect(heard).toHaveLength(count);
    expect(audio.meterWatches).toEqual([true, true, false]);
  } finally {
    vi.useRealTimers();
  }
});

// Ten seconds at 48 kHz and 30 fps.
const engineTrack = (id: string, patch: Partial<EngineTrack> = {}): EngineTrack => ({
  id,
  mediaPath: null,
  sampleRate: 48000,
  frames: 480000,
  preRollSamples: 0,
  frameRate: "30",
  offsetFrames: 0,
  ltcChannels: [],
  mainGainDb: 0,
  aux: [null, null],
  ...patch,
});

test("MemoryAudio loops a track it was given, as the engine does", async () => {
  const audio = new MemoryAudio();
  const heard: EngineTransportState[] = [];
  audio.onTransport((state) => heard.push(state));
  const range = { trackId: "a", startSeconds: 1, endSeconds: 2 };
  // A track the engine was never given, or a time that is not one, is refused.
  await expect(audio.setLoop(range)).rejects.toMatchObject({ code: "invalid" });
  audio.setTracks([engineTrack("a")]);
  for (const bad of [-1, Number.NaN, Number.POSITIVE_INFINITY]) {
    await expect(audio.setLoop({ ...range, startSeconds: bad })).rejects.toMatchObject({
      code: "invalid",
    });
  }
  await audio.setLoop(range);
  expect(audio.sent.at(-1)).toEqual(["loop", range]);

  const play = (positionSamples: number, trackId = "a") =>
    audio.emitTransport({ status: "playing", trackId, positionSamples });
  play(47000);
  play(96500);
  // Past B by 500 samples: back at A plus those 500.
  expect(heard.at(-1)).toMatchObject({
    positionSamples: 48500,
    loop: { startSeconds: 1, endSeconds: 2 },
  });
  // A seek past B plays on; another track does not loop.
  audio.seek(1, 200000);
  play(200000);
  play(210000);
  expect(heard.at(-1)?.positionSamples).toBe(210000);
  play(96500, "b");
  expect(heard.at(-1)).toMatchObject({ positionSamples: 96500, loop: null });
  // Chasing, the engine does not loop.
  audio.emitTransport({ status: "playing", trackId: "a", positionSamples: 47000, driver: "chase" });
  expect(heard.at(-1)?.loop).toBeNull();

  await audio.setLoop(null);
  play(47000);
  play(96500);
  expect(heard.at(-1)).toMatchObject({ positionSamples: 96500, loop: null });
});

test("MemoryAudio knows only the tracks the engine holds now", async () => {
  const audio = new MemoryAudio();
  const range = (trackId: string) => ({ trackId, startSeconds: 1, endSeconds: 2 });
  audio.setTracks([engineTrack("old")]);
  audio.setTracks([engineTrack("new")]);
  await expect(audio.setLoop(range("old"))).rejects.toMatchObject({ code: "invalid" });
  await audio.setLoop(range("new"));
  // A loaded or next track outlives a new show list; a frame rate the engine refuses does not count.
  audio.load(1, engineTrack("playing"));
  expect(audio.sent.at(-1)).toEqual(["load", 1, engineTrack("playing")]);
  audio.setNext(engineTrack("odd", { frameRate: "23.976" as EngineTrack["frameRate"] }), "stop");
  audio.load(2, engineTrack("carrier"), { next: engineTrack("carried"), endAction: "playNext" });
  audio.setTracks([]);
  await audio.setLoop(range("playing"));
  await audio.setLoop(range("carried"));
  await expect(audio.setLoop(range("odd"))).rejects.toMatchObject({ code: "invalid" });
  // A time past the track, however large, is refused rather than wrapped.
  for (const end of [10.001, 1e30]) {
    await expect(audio.setLoop({ ...range("playing"), endSeconds: end })).rejects.toMatchObject({
      code: "invalid",
    });
  }
});

test("MemoryAudio plays the loop as the core fits it", async () => {
  const audio = new MemoryAudio();
  const heard: EngineTransportState[] = [];
  audio.onTransport((state) => heard.push(state));
  audio.setTracks([engineTrack("a")]);
  const report = async (startSeconds: number, endSeconds: number) => {
    await audio.setLoop({ trackId: "a", startSeconds, endSeconds });
    audio.emitTransport({ status: "paused", trackId: "a", positionSamples: 0 });
    return heard.at(-1)?.loop;
  };
  // B before A is turned round; the ends are whole samples.
  expect(await report(3, 1)).toEqual({ startSeconds: 1, endSeconds: 3 });
  expect(await report(1.00001, 2)).toEqual({ startSeconds: 48000 / 48000, endSeconds: 2 });
  // Less than a frame (1600 samples) is no loop, though the command was taken.
  expect(await report(1, 1 + 1599 / 48000)).toBeNull();
  expect(await report(1, 1 + 1600 / 48000)).toEqual({
    startSeconds: 1,
    endSeconds: 1 + 1600 / 48000,
  });
});

test("MemoryAudio drops a loop while chasing, and the chase ends the one it had", async () => {
  const audio = new MemoryAudio();
  const heard: EngineTransportState[] = [];
  audio.onTransport((state) => heard.push(state));
  audio.setTracks([engineTrack("a")]);
  await audio.setLoop({ trackId: "a", startSeconds: 1, endSeconds: 2 });
  audio.emitTransport({ trackId: "a", driver: "chase" });
  expect(audio.loop).toBeNull();
  await audio.setLoop({ trackId: "a", startSeconds: 1, endSeconds: 2 });
  expect(audio.loop).toBeNull();
  // Back to following the app, the loop stays off until it is set again.
  audio.emitTransport({ trackId: "a", driver: "app" });
  expect(heard.at(-1)?.loop).toBeNull();
  await audio.setLoop({ trackId: "a", startSeconds: 1, endSeconds: 2 });
  audio.emitTransport({ trackId: "a", driver: "app" });
  expect(heard.at(-1)?.loop).toEqual({ startSeconds: 1, endSeconds: 2 });
});

test("a served video gets a stable address whose v goes up", async () => {
  const backend = new MemoryBackend();
  const one = await backend.serveVideo("t1", "aux1", "/show/intro.mp4");
  const two = await backend.serveVideo("t1", "aux1", "/show/other.MOV");
  const three = await backend.serveVideo("t 2", "aux2", "/show/intro.webm");
  expect([one, two, three]).toEqual([
    "memory-media://localhost/t1/aux1?v=1",
    "memory-media://localhost/t1/aux1?v=2",
    "memory-media://localhost/t%202/aux2?v=3",
  ]);
  expect(backend.servedVideo("t1", "aux1")).toBe("/show/other.MOV");
  await backend.unserveVideo("t1", "aux1");
  expect(backend.servedVideo("t1", "aux1")).toBeNull();
  await backend.clearVideos();
  expect(backend.servedVideo("t 2", "aux2")).toBeNull();
});

test("a video that is not a video file, or missing, is refused", async () => {
  const backend = new MemoryBackend();
  backend.markMediaMissing("/show/gone.mp4");
  for (const path of ["/show/notes.txt", "/show/a.wav", "/show/gone.mp4"]) {
    await expect(backend.serveVideo("t1", "aux1", path), path).rejects.toMatchObject({
      code: "invalid",
    });
  }
  // Only the two video slots serve.
  await expect(backend.serveVideo("t1", "main" as "aux1", "/show/a.mp4")).rejects.toMatchObject({
    code: "invalid",
  });
});

test("opening a project forgets the videos served before", async () => {
  const backend = new MemoryBackend();
  await backend.saveProject("/show/a.cuebo", doc);
  await backend.serveVideo("t1", "aux1", "/show/intro.mp4");
  await backend.openProject("/show/a.cuebo");
  expect(backend.servedVideo("t1", "aux1")).toBeNull();
});

test("a media reference from before version 6 opens with offset 0, shown and muted", async () => {
  const backend = new MemoryBackend();
  const old = structuredClone(doc);
  old.tracks[0]!.media.aux1 = { relativePath: null, absolutePath: "/show/a.mp4" } as never;
  backend.seedProject("/show/old.cuebo", old);
  const opened = await backend.openProject("/show/old.cuebo");
  expect(opened.project.tracks[0]?.media.aux1).toEqual({
    relativePath: null,
    absolutePath: "/show/a.mp4",
    offsetSeconds: 0,
    hidden: false,
    gainDb: 0,
    muted: true,
  });
});

test("the memory engine hears a playing position at the moment it reports it", () => {
  vi.useFakeTimers();
  vi.setSystemTime(1_765_000_000_000);
  const audio = new MemoryAudio();
  const seen: (number | null)[] = [];
  audio.onTransport((state) => seen.push(state.heardAtMs));
  audio.emitTransport({ status: "playing", positionSamples: 4800 });
  audio.emitTransport({ status: "paused" });
  audio.emitTransport({ status: "playing", heardAtMs: 5 });
  vi.useRealTimers();
  expect(seen).toEqual([1_765_000_000_000, null, 5]);
});

test("MemoryAudio's cache is cleared once, and says what it keeps and why some stayed", async () => {
  const audio = new MemoryAudio();
  expect(await audio.status()).toMatchObject({ underruns: 0, preparing: null });
  audio.cacheBytes = 5_000_000;
  expect(await audio.clearCache()).toEqual({ removedBytes: 5_000_000, keptBytes: 0, failed: null });
  audio.cacheKept = 300;
  audio.cacheFailure = "1 file in the cache could not be removed";
  expect(await audio.clearCache()).toEqual({
    removedBytes: 0,
    keptBytes: 300,
    failed: "1 file in the cache could not be removed",
  });
  expect(audio.sent.filter(([name]) => name === "clearCache")).toHaveLength(2);
});

/** project-v6.cuebo as the shell hands it over, with its second type hidden. */
function v6Project(): ProjectDocument {
  const { format: _, schemaVersion: __, ...project } = JSON.parse(readFixture("project-v6.cuebo"));
  project.cueTypes[1].hidden = true;
  return project;
}

test("a v6 project opens project wide with nothing hidden per track, and looks as it did", async () => {
  const backend = new MemoryBackend();
  backend.seedProject("/show/v6.cuebo", v6Project());
  const opened = (await backend.openProject("/show/v6.cuebo")).project;
  expect(opened.cueTypeVisibility).toBe("project");
  expect(opened.tracks.map((track) => track.hiddenCueTypes)).toEqual([[], [], []]);
  const shown = opened.cueTypes.filter((type) => type.id !== "type-sound").map((type) => type.id);
  for (const track of opened.tracks) {
    expect(shownTypes(opened, track.id).map((type) => type.id)).toEqual(shown);
  }

  await backend.saveProject("/show/v6.cuebo", opened);
  expect((await backend.openProject("/show/v6.cuebo")).project).toEqual(opened);
});

test("hidden lists come back tidied as the shell tidies them, from a seed or a save", async () => {
  const backend = new MemoryBackend();
  const messy = v6Project();
  messy.cueTypeVisibility = "perTrack";
  const [first, second] = messy.tracks;
  if (!first || !second) throw new Error("no tracks");
  first.hiddenCueTypes = ["type-video", "gone", "type-lighting", "type-video"];
  backend.seedProject("/show/messy.cuebo", messy);
  const opened = (await backend.openProject("/show/messy.cuebo")).project;
  expect(opened.tracks[0]?.hiddenCueTypes).toEqual(["type-lighting", "type-video"]);

  second.hiddenCueTypes = ["type-notes", "type-sound", "type-notes"];
  await backend.saveProject("/show/messy.cuebo", messy);
  const saved = (await backend.openProject("/show/messy.cuebo")).project;
  expect(saved.tracks[1]?.hiddenCueTypes).toEqual(["type-sound", "type-notes"]);
});

test("MemoryAudio says what slot 1 waits for, and is running until told", async () => {
  const audio = new MemoryAudio();
  const heard: unknown[] = [];
  audio.onStatus((status) => heard.push(status.musicSlot?.state));
  expect((await audio.status()).musicSlot).toBeUndefined();
  audio.setMusicSlot({ state: "notConnected", wanted: "Scarlett", lastChannels: 4 });
  expect((await audio.status()).musicSlot).toEqual({
    state: "notConnected",
    wanted: "Scarlett",
    lastChannels: 4,
  });
  audio.setMusicSlot({ state: "running" });
  expect((await audio.status()).musicSlot).toEqual({
    state: "running",
    wanted: "Scarlett",
    lastChannels: 4,
  });
  expect(heard).toEqual(["notConnected", "running"]);
});

/** A project file as the shell hands it over. */
function fixtureProject(name: string): ProjectDocument {
  const { format: _, schemaVersion: __, ...project } = JSON.parse(readFixture(name));
  return project;
}

const mixOf = (project: ProjectDocument) =>
  project.tracks.map((track) =>
    (["main", "aux1", "aux2"] as const).map((slot) => {
      const media = track.media[slot];
      return media ? [media.gainDb, media.muted] : null;
    }),
  );

test("a v8 project keeps each slot's volume and mute through open and save", async () => {
  const backend = new MemoryBackend();
  const seeded = fixtureProject("project-v8.cuebo");
  backend.seedProject("/show/v8.cuebo", seeded);
  const opened = (await backend.openProject("/show/v8.cuebo")).project;
  expect(opened.tracks.map((track) => track.media)).toEqual(
    seeded.tracks.map((track) => track.media),
  );
  expect(mixOf(opened)).toEqual([
    [[-6, false], [-12.5, false], null],
    [[0, false], null, [0, true]],
    [[0, false], [-3, false], null],
  ]);
  await backend.saveProject("/show/v8.cuebo", opened);
  expect((await backend.openProject("/show/v8.cuebo")).project).toEqual(opened);
});

test("a v7 project opens with its aux slots muted and its main slot not", async () => {
  const backend = new MemoryBackend();
  backend.seedProject("/show/v7.cuebo", fixtureProject("project-v7.cuebo"));
  const opened = (await backend.openProject("/show/v7.cuebo")).project;
  expect(mixOf(opened)).toEqual([
    [[0, false], [0, true], null],
    [[0, false], null, [0, true]],
    [[0, false], null, null],
  ]);
  await backend.saveProject("/show/v7.cuebo", opened);
  expect((await backend.openProject("/show/v7.cuebo")).project).toEqual(opened);
});
