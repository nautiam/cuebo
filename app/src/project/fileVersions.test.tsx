import { act, screen, within } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { MemoryAudio, MemoryBackend } from "../backend/memory";
import type { EngineTrack, MediaAnalysis } from "../backend/port";
import { useDocument } from "../document/store";
import { updateSection } from "../settings/store";
import { useShowMode } from "../show/showMode";
import { openApp, sampleProject } from "../test/app";
import { createTransport } from "../transport";
import { loopFor, setLoopRange } from "../transport/loop";
import { addAskedFiles } from "./addFiles";
import { forgetMedia, trackLength } from "./mediaCache";

const A = "/music/a.wav";
const B = "/music/b.wav";
const RATE = 48_000;

/** The files both the engine and the waveform are read from. */
class Disk {
  private files = new Map<string, { version: number; seconds: number }>();
  /** Every look at this file finds it written once more. */
  growing: string | null = null;
  /** Half written: the engine opens them, but they cannot be read through. */
  readonly broken = new Set<string>();
  readonly rates = new Map<string, number>();

  write(path: string, seconds: number) {
    this.files.set(path, { version: (this.files.get(path)?.version ?? 0) + 1, seconds });
  }

  /** The file as it was before, with the date it had. */
  putBack(path: string, version: number, seconds: number) {
    this.files.set(path, { version, seconds });
  }

  look(path: string) {
    const file = this.files.get(path) ?? { version: 0, seconds: 60 };
    if (path === this.growing) this.write(path, file.seconds + 1);
    return { stamp: `${file.version}@1`, seconds: file.seconds };
  }
}

/** Reads files as the engine does: a load looks at the disk, an edit of the same music does not. */
class DiskAudio extends MemoryAudio {
  private loaded: EngineTrack | null = null;
  private next: EngineTrack | null = null;
  private stamps = new Map<string, string>();

  constructor(private readonly disk: Disk) {
    super();
  }

  private read(track: EngineTrack | null, next: EngineTrack | null | undefined, again: boolean) {
    const file = (path: string | null | undefined, look: boolean) => {
      if (!path) return null;
      if (look || !this.stamps.has(path)) this.stamps.set(path, this.disk.look(path).stamp);
      return { path, stamp: this.stamps.get(path) ?? "" };
    };
    const same = this.loaded?.id === track?.id && this.loaded?.mediaPath === track?.mediaPath;
    const wentOn = !!track && track === this.next;
    const look = again || (!same && !wentOn);
    this.loaded = track;
    this.next = next ?? null;
    const files: [ReturnType<typeof file>, ReturnType<typeof file>, ReturnType<typeof file>] = [
      file(track?.mediaPath, look),
      file(track?.aux[0]?.path, look),
      file(track?.aux[1]?.path, look),
    ];
    const nextFile = file(next?.mediaPath, look);
    return { files, nextFile };
  }

  /** Heard later, as every event of the engine. */
  private tell(files: ReturnType<DiskAudio["read"]>) {
    setTimeout(() => act(() => this.setStatus(files)), 0);
  }

  /** Gone on to its next track with the files read ahead: told before where the playhead is. */
  goOn() {
    this.setStatus(this.read(this.next, null, false));
  }

  override emitTransport(state: Parameters<MemoryAudio["emitTransport"]>[0]) {
    if (this.next && state.trackId === this.next.id) this.goOn();
    super.emitTransport(state);
  }

  override load(...args: Parameters<MemoryAudio["load"]>) {
    super.load(...args);
    this.tell(this.read(args[1], args[2]?.next, true));
  }

  override edit(...args: Parameters<MemoryAudio["edit"]>) {
    super.edit(...args);
    this.tell(this.read(args[1], args[2]?.next, false));
  }

  /** A next track of the same file keeps the music read ahead, whatever its length. */
  override setNext(...args: Parameters<MemoryAudio["setNext"]>) {
    super.setNext(...args);
    const path = args[0]?.mediaPath;
    if (path && path !== this.next?.mediaPath) this.stamps.set(path, this.disk.look(path).stamp);
    this.next = args[0];
    const nextFile = path ? { path, stamp: this.stamps.get(path) ?? "" } : null;
    setTimeout(() => act(() => this.setStatus({ nextFile })), 0);
  }
}

class DiskBackend extends MemoryBackend {
  readonly disk = new Disk();
  override readonly audio: DiskAudio = new DiskAudio(this.disk);

  override async analyzeMedia(...args: Parameters<MemoryBackend["analyzeMedia"]>) {
    const { stamp, seconds } = this.disk.look(args[0]);
    if (this.disk.broken.has(args[0])) {
      this.seedMedia(args[0], { code: "decode", message: "half written" });
      return super.analyzeMedia(...args);
    }
    const sampleRate = this.disk.rates.get(args[0]) ?? RATE;
    const frames = seconds * sampleRate;
    const buckets = Math.ceil(frames / 256);
    const analysis: MediaAnalysis = {
      sampleRate,
      channels: 2,
      frames,
      framesPerBucket: 256,
      min: new Float32Array(buckets),
      max: new Float32Array(buckets),
      ltcHint: null,
    };
    this.seedMedia(args[0], analysis);
    return { ...(await super.analyzeMedia(...args)), stamp };
  }
}

const settle = () => act(() => new Promise((resolve) => setTimeout(resolve, 60)));

const slot = { relativePath: null, offsetSeconds: 0, hidden: false, gainDb: 0, muted: false };

/** The project opened with `aux` as Media 2 of its first track. */
async function opened(paths: string[], aux?: string) {
  const backend = new DiskBackend();
  for (const path of paths) backend.disk.write(path, 60);
  const doc = sampleProject(paths);
  for (const track of doc.tracks) track.endOfTrack = "playNext";
  if (aux && doc.tracks[0]) {
    backend.disk.write(aux, 60);
    doc.tracks[0].media.aux1 = { ...slot, absolutePath: aux };
  }
  const transport = createTransport(backend, () => 0);
  const app = await openApp(doc, backend, transport);
  const ids = doc.tracks.map((track) => track.id);
  const [first = "", second = ""] = ids;
  await settle();
  expect(trackLength(first)?.frames).toBe(60 * RATE);
  const select = async (id: string) => {
    act(() => useDocument.getState().selectTrack(id));
    await settle();
  };
  const heard = (trackId: string, status: "playing" | "paused" | "stopped" = "playing") =>
    act(() => backend.audio.emitTransport({ trackId, status, positionSamples: RATE }));
  const play = (trackId: string) => {
    act(() => transport.play());
    heard(trackId);
  };
  const reads = (path: string) => backend.analyses().filter(([read]) => read === path).length;
  /** What the engine was told to load: how, the track and its length in seconds. */
  const loads = () =>
    backend.audio.sent.flatMap(([name, , track]) => {
      if (name !== "load" && name !== "edit") return [];
      const { id, frames } = track as EngineTrack;
      return [[name, id, frames / RATE]];
    });
  /** What the engine was told of the next track since `from` commands. */
  const nexts = (from: number) =>
    backend.audio.sent.slice(from).flatMap(([name, next]) => (name === "next" ? [next] : []));
  return {
    ...app,
    nexts,
    backend,
    disk: backend.disk,
    transport,
    first,
    second,
    select,
    heard,
    play,
    reads,
    loads,
  };
}

test.each([90, 30])("a track chosen again has its changed file's length, %i s", async (seconds) => {
  const { disk, first, second, select, reads, loads } = await opened([A, B]);
  await select(second);
  disk.write(A, seconds);
  await select(first);
  expect(trackLength(first)?.frames).toBe(seconds * RATE);
  expect(loads().at(-1)).toEqual(["edit", first, seconds]);
  expect(reads(A)).toBe(2);
  expect(reads(B)).toBe(1);
});

test("a file that did not change is not read again", async () => {
  const { first, second, select, reads } = await opened([A, B]);
  await select(second);
  await select(first);
  expect([reads(A), reads(B)]).toEqual([1, 1]);
});

test("a play before the engine has told takes the new length while it plays", async () => {
  const { disk, first, second, select, play, heard, reads, loads, transport } = await opened([
    A,
    B,
  ]);
  await select(second);
  disk.write(A, 90);
  act(() => useDocument.getState().selectTrack(first));
  play(first);
  const before = loads().length;
  const shown = new Set<string>();
  const stop = transport.subscribe((state) => shown.add(state.status));
  await settle();
  stop();
  expect(trackLength(first)?.frames).toBe(90 * RATE);
  // The engine has the new music already: it is told the length, and reads nothing again.
  expect(loads().slice(before)).toEqual([["edit", first, 90]]);
  expect(transport.getState()).toMatchObject({ status: "playing", trackId: first });
  // OSC status out would tell of a stop.
  expect([...shown].filter((status) => status !== "playing")).toEqual([]);
  act(() => transport.pause());
  heard(first, "paused");
  await settle();
  expect(loads().slice(before)).toHaveLength(1);
  expect(transport.getState().positionSamples).toBe(RATE);
  expect(reads(A)).toBe(2);
});

test("a file written on and on is read once more for each load, and its track plays", async () => {
  const { disk, first, second, select, play, reads, loads, transport } = await opened([A, B]);
  await select(second);
  const looks = reads(A);
  disk.write(A, 60);
  disk.growing = A;
  await select(first);
  await settle();
  expect(reads(A)).toBe(looks + 1);
  const before = loads().length;
  play(first);
  await settle();
  expect(loads().slice(before)).toEqual([]);
  expect(transport.getState()).toMatchObject({ status: "playing", trackId: first });
  act(() => transport.pause());
  await settle();
  await select(second);
  await select(first);
  expect(reads(A)).toBe(looks + 2);
});

test("a changed file read ahead for the next track is measured before the engine goes on to it", async () => {
  const { backend, disk, first, second, play, heard, select, loads } = await opened([A, B]);
  await select(second);
  disk.write(B, 90);
  const from = backend.audio.sent.length;
  await select(first);
  expect(trackLength(second)?.frames).toBe(90 * RATE);
  const promised = backend.audio.sent
    .slice(from)
    .flatMap(([name, next]) => (name === "next" ? [next] : []));
  // Never without a next track: the music would stop at the end.
  expect(promised).not.toContain(null);
  play(first);
  const before = loads().length;
  heard(second);
  await settle();
  expect(loads().slice(before)).toEqual([]);
});

test("a file shorter than where it plays by then goes on to the next track", async () => {
  const show = await opened([A, B]);
  const { backend, disk, first, second, select, transport } = show;
  await select(second);
  disk.write(A, 20);
  const release = backend.holdAnalyses();
  await select(first);
  act(() => transport.seek(30 * RATE));
  act(() => transport.play());
  act(() =>
    backend.audio.emitTransport({
      trackId: first,
      status: "playing",
      positionSamples: 30 * RATE,
    }),
  );
  release();
  await settle();
  const [, , track, promise, resume] =
    backend.audio.sent.filter(([name]) => name === "edit").at(-1) ?? [];
  expect(track).toMatchObject({ id: first, frames: 20 * RATE });
  expect(promise).toMatchObject({ next: { id: second }, endAction: "playNext" });
  // The engine plays, and does not need it; one that had stopped is not to start over.
  expect(resume).toEqual({ positionSamples: 30 * RATE, play: false });
  expect(transport.getState().status).toBe("playing");
  show.heard(second);
  await settle();
  expect(transport.getState()).toMatchObject({ status: "playing", trackId: second });
  expect(useDocument.getState().selectedTrackId).toBe(second);
});

test("a play still waiting past the new end of its file stands there", async () => {
  const { backend, disk, first, second, select, transport } = await opened([A, B]);
  await select(second);
  disk.write(A, 20);
  const release = backend.holdAnalyses();
  await select(first);
  act(() => transport.seek(30 * RATE));
  act(() => transport.play());
  act(() =>
    backend.audio.emitTransport({
      trackId: first,
      status: "stopped",
      positionSamples: 30 * RATE,
      playPending: true,
    }),
  );
  release();
  await settle();
  expect(backend.audio.sent.filter(([name]) => name === "edit").at(-1)?.[4]).toEqual({
    positionSamples: 20 * RATE,
    play: false,
  });
  expect(transport.getState()).toMatchObject({ status: "stopped", positionSamples: 20 * RATE });
});

test("a read that ends once the engine went on to its track does not stop it", async () => {
  const { backend, disk, first, second, play, heard, select, loads, transport } = await opened([
    A,
    B,
  ]);
  await select(second);
  disk.write(B, 90);
  const release = backend.holdAnalyses();
  await select(first);
  play(first);
  const before = loads().length;
  heard(second);
  await settle();
  release();
  await settle();
  // The engine plays the new file already, and takes its length without a stop.
  expect(loads().slice(before)).toEqual([["edit", second, 90]]);
  expect(transport.getState()).toMatchObject({ status: "playing", trackId: second });
  expect(trackLength(second)?.frames).toBe(90 * RATE);
  heard(second, "stopped");
  await settle();
  expect(loads().slice(before)).toHaveLength(1);
});

test("the playing file, read again for another track, is loaded once when its track stops", async () => {
  const { disk, first, play, heard, reads, loads } = await opened([A, B]);
  play(first);
  const before = loads().length;
  disk.write(A, 90);
  act(() => forgetMedia(A));
  await settle();
  expect(loads().slice(before)).toEqual([]);
  heard(first, "stopped");
  await settle();
  expect(loads().slice(before)).toEqual([["load", first, 90]]);
  expect(trackLength(first)?.frames).toBe(90 * RATE);
  expect(reads(A)).toBe(2);
});

test("cues past the end of the shorter file stay in the project", async () => {
  const { disk, first, second, select } = await opened([A, B]);
  const { addCues, document } = useDocument.getState();
  const typeId = document.cueTypes[0]?.id ?? "";
  act(() => void addCues([{ trackId: first, typeId, frame: 50 * 30 }]));
  const cues = () => useDocument.getState().document.cues;
  const before = cues();
  expect(before).toHaveLength(1);
  await select(second);
  disk.write(A, 30);
  await select(first);
  expect(trackLength(first)?.frames).toBe(30 * RATE);
  expect(cues()).toEqual(before);
});

test("in Show Mode a changed file is read again as well, and no dialog opens", async () => {
  const { disk, first, second, select } = await opened([A, B]);
  await select(second);
  disk.write(A, 90);
  act(() => useShowMode.setState({ on: true }));
  await select(first);
  expect(trackLength(first)?.frames).toBe(90 * RATE);
  expect(screen.queryByRole("dialog")).toBeNull();
  act(() => useShowMode.setState({ on: false }));
});

const CLIP = "/v/clip.mp4";
const SONG = "/music/stems.wav";

type Show = Awaited<ReturnType<typeof opened>>;

async function pick({ backend, user }: Show, open: string, choose: string, path: string) {
  await user.click(screen.getByRole("button", { name: open }));
  const dialog = within(await screen.findByRole("dialog"));
  backend.queuePick(path);
  await user.click(dialog.getAllByRole("button", { name: choose })[0] as HTMLElement);
  // Done takes what the dialog shows, and the pick comes a moment later.
  await settle();
  await user.click(dialog.getByRole("button", { name: /^(Done|Add Track)$/ }));
  await settle();
}

const pickMedia2 = (show: Show, path: string) =>
  pick(show, "Edit", "Choose a file for Media 2", path);

const media2 = async ({ backend }: Show) => (await backend.audio.status()).files?.[1]?.stamp;

test("the same file picked again for Media 2 is heard as it is now, where the playhead stands", async () => {
  const show = await opened([A, B], SONG);
  act(() => show.transport.seek(5 * RATE));
  show.disk.write(SONG, 30);
  const before = show.loads().length;
  await pickMedia2(show, SONG);
  expect(await media2(show)).toBe("2@1");
  expect(show.loads().slice(before)).toEqual([["load", show.first, 60]]);
  expect(show.transport.getState().positionSamples).toBe(5 * RATE);
});

test("while the track plays, that waits for the pause", async () => {
  const show = await opened([A, B], SONG);
  show.play(show.first);
  show.disk.write(SONG, 30);
  const before = show.loads().length;
  await pickMedia2(show, SONG);
  expect(show.loads().slice(before)).toEqual([]);
  expect(show.transport.getState().status).toBe("playing");
  act(() => show.transport.pause());
  show.heard(show.first, "paused");
  await settle();
  expect(await media2(show)).toBe("2@1");
  expect(show.loads().slice(before)).toEqual([["load", show.first, 60]]);
});

test("another file for Media 2 loads the track once", async () => {
  const show = await opened([A, B], SONG);
  const before = show.loads().length;
  await pickMedia2(show, "/music/other.wav");
  expect(show.loads().slice(before)).toEqual([["edit", show.first, 60]]);
});

test("a changed video gets a new address when its track is loaded, never while it plays", async () => {
  const show = await opened([A, B], CLIP);
  const serve = vi.spyOn(show.backend, "serveVideo");
  await show.select(show.second);
  await show.select(show.first);
  expect(serve).not.toHaveBeenCalled();
  await show.select(show.second);
  show.disk.write(CLIP, 30);
  act(() => useDocument.getState().selectTrack(show.first));
  show.play(show.first);
  await settle();
  expect(serve).not.toHaveBeenCalled();
  act(() => show.transport.pause());
  await settle();
  expect(serve.mock.calls).toEqual([[show.first, "aux1", CLIP]]);
});

test("the track's own file picked again in its dialog is read as it is now", async () => {
  const show = await opened([A, B]);
  show.disk.write(A, 90);
  await pick(show, "Edit", "Choose File…", A);
  expect(trackLength(show.first)?.frames).toBe(90 * RATE);
  expect((await show.backend.audio.status()).files?.[0]?.stamp).toBe("2@1");
  expect(show.loads().at(-1)).toEqual(["load", show.first, 90]);
});

const added = () => trackLength(useDocument.getState().document.tracks.at(-1)?.id ?? "")?.frames;

test("a new track with a file read before has it as it is now", async () => {
  const show = await opened([A, B]);
  show.disk.write(A, 90);
  // The third is neither loaded nor read ahead, so the engine says nothing of it.
  act(() => addAskedFiles([B, "/music/c.wav", A], false));
  await settle();
  expect(added()).toBe(90 * RATE);
});

test("a new track made in the dialog has its file as it is now", async () => {
  const show = await opened([A, B]);
  show.disk.write(B, 90);
  await pick(show, "New Track", "Choose File…", B);
  expect(useDocument.getState().document.tracks).toHaveLength(3);
  expect(added()).toBe(90 * RATE);
});

test("the playing file changed to another sample rate is loaded again at the pause, and plays", async () => {
  const { backend, disk, first, play, heard, loads, transport } = await opened([A, B]);
  play(first);
  disk.rates.set(A, 44_100);
  disk.write(A, 60);
  act(() => forgetMedia(A));
  await settle();
  const before = loads().length;
  act(() => transport.pause());
  heard(first, "paused");
  await settle();
  // In seconds of 48 kHz: the 60 s at 44.1 kHz.
  expect(loads().slice(before)).toEqual([["load", first, (60 * 44_100) / RATE]]);
  expect((await backend.audio.status()).files?.[0]?.stamp).toBe("2@1");
  expect(transport.getState().sampleRate).toBe(44_100);
  act(() => transport.play());
  expect(backend.audio.sent.at(-1)?.[0]).toBe("play");
});

test("a changed file that cannot be read keeps its track as it was until chosen again", async () => {
  const { disk, first, second, select, reads, loads } = await opened([A, B]);
  await select(second);
  disk.write(A, 90);
  disk.broken.add(A);
  await select(first);
  expect(trackLength(first)?.frames).toBe(60 * RATE);
  expect(loads().at(-1)).toEqual(["load", first, 60]);
  await settle();
  expect(reads(A)).toBe(2);
  // Once for each time it is chosen.
  await select(second);
  await select(first);
  expect(trackLength(first)?.frames).toBe(60 * RATE);
  expect(reads(A)).toBe(3);
  disk.broken.delete(A);
  await select(second);
  await select(first);
  expect(trackLength(first)?.frames).toBe(90 * RATE);
  expect(reads(A)).toBe(4);
  await select(second);
  await select(first);
  expect(reads(A)).toBe(4);
});

test("a file that could not be read the first time is read again when its track is chosen", async () => {
  const { disk, first, select, reads } = await opened([A, B]);
  const C = "/music/c.wav";
  disk.write(C, 60);
  disk.broken.add(C);
  act(() => addAskedFiles([C], false));
  await settle();
  const third = useDocument.getState().document.tracks.at(-1)?.id ?? "";
  await select(first);
  const looks = reads(C);
  await select(third);
  expect(trackLength(third)).toBeNull();
  expect(reads(C)).toBe(looks + 1);
  disk.broken.delete(C);
  await select(first);
  await select(third);
  expect(trackLength(third)?.frames).toBe(60 * RATE);
  expect(reads(C)).toBe(looks + 2);
});

test("a next track whose changed file cannot be read stays promised, and plays on", async () => {
  const show = await opened([A, B]);
  const { backend, disk, first, second, play, heard, select, loads, transport } = show;
  await select(second);
  disk.write(B, 90);
  disk.broken.add(B);
  const from = backend.audio.sent.length;
  await select(first);
  play(first);
  expect(show.nexts(from)).not.toContain(null);
  const before = loads().length;
  heard(second);
  await settle();
  expect(transport.getState()).toMatchObject({ status: "playing", trackId: second });
  heard(second, "paused");
  await settle();
  expect(loads().slice(before)).toEqual([]);
  expect(trackLength(second)?.frames).toBe(60 * RATE);
});

test("the playing file that cannot be read again leaves its track as it is, also once paused", async () => {
  const { disk, first, play, heard, loads, transport } = await opened([A, B]);
  play(first);
  disk.write(A, 90);
  disk.broken.add(A);
  const before = loads().length;
  act(() => forgetMedia(A));
  await settle();
  act(() => transport.pause());
  heard(first, "paused");
  await settle();
  expect(loads().slice(before)).toEqual([]);
  expect(trackLength(first)?.frames).toBe(60 * RATE);
});

test.each([false, true])(
  "a changed video that is the music too gets its new address at once, played first: %s",
  async (played) => {
    const show = await opened([CLIP, B], CLIP);
    const serve = vi.spyOn(show.backend, "serveVideo");
    await show.select(show.second);
    show.disk.write(CLIP, 30);
    const looks = show.reads(CLIP);
    act(() => useDocument.getState().selectTrack(show.first));
    if (played) {
      show.play(show.first);
      await settle();
      expect(serve).not.toHaveBeenCalled();
      act(() => show.transport.pause());
      show.heard(show.first, "paused");
    }
    await settle();
    expect(serve.mock.calls).toEqual([[show.first, "aux1", CLIP]]);
    expect(trackLength(show.first)?.frames).toBe(30 * RATE);
    expect(show.reads(CLIP)).toBe(looks + 1);
    await show.select(show.second);
    await show.select(show.first);
    expect(serve).toHaveBeenCalledTimes(1);
  },
);

test("a chase that stands for a moment is not cut by the load owed: that waits for its end", async () => {
  const { backend, disk, first, loads } = await opened([A, B]);
  const chase = async (status: "playing" | "paused" | "stopped", driver: "chase" | "app") => {
    act(() =>
      backend.audio.emitTransport({ trackId: first, status, positionSamples: RATE, driver }),
    );
    await settle();
  };
  await chase("playing", "chase");
  disk.write(A, 90);
  const before = loads().length;
  act(() => forgetMedia(A));
  await settle();
  await chase("paused", "chase");
  await chase("playing", "chase");
  await chase("stopped", "chase");
  expect(loads().slice(before)).toEqual([]);
  await chase("paused", "app");
  expect(loads().slice(before)).toEqual([["load", first, 90]]);
  expect(trackLength(first)?.frames).toBe(90 * RATE);
});

test("a file read again while a chase waits for its timecode leaves the track loaded", async () => {
  const { backend, disk, first, loads } = await opened([A, B]);
  act(() =>
    backend.audio.emitTransport({
      trackId: first,
      status: "stopped",
      positionSamples: 0,
      driver: "chase",
    }),
  );
  disk.write(A, 90);
  const before = loads().length;
  act(() => forgetMedia(A));
  await settle();
  expect(loads().slice(before)).toEqual([]);
});

test("a picked file that cannot be read is not tried again until its track is chosen", async () => {
  const { disk, first, reads } = await opened([A, B]);
  disk.write(A, 90);
  disk.broken.add(A);
  act(() => forgetMedia(A));
  await settle();
  await settle();
  expect(reads(A)).toBe(2);
  expect(trackLength(first)?.frames).toBe(60 * RATE);
});

test("an A-B loop plays on while its file is read again, and fits the new length at the pause", async () => {
  const { backend, disk, first, play, heard, loads, transport } = await opened([A, B]);
  const loops = () =>
    backend.audio.sent.flatMap(([name, range]) => (name === "loop" ? [range] : []));
  act(() => setLoopRange(first, 20, 50));
  await settle();
  const range = (startSeconds: number, endSeconds: number) => ({
    trackId: first,
    startSeconds,
    endSeconds,
  });
  expect(loops()).toEqual([range(20, 50)]);
  play(first);
  disk.write(A, 30);
  const before = loads().length;
  act(() => forgetMedia(A));
  await settle();
  expect(loops()).toHaveLength(1);
  expect(loads().slice(before)).toEqual([]);
  expect(transport.getState().status).toBe("playing");
  act(() => transport.pause());
  heard(first, "paused");
  await settle();
  expect(loads().slice(before)).toEqual([["load", first, 30]]);
  expect(loops().at(-1)).toEqual(range(20, 30));
  expect(loopFor(first)).toEqual({ a: 20, b: 50, on: true });
});

test("under a chase, a chosen track whose file has another sample rate plays: nothing else would", async () => {
  const { backend, disk, first, second, select, loads, transport } = await opened([A, B]);
  const chase = async (trackId: string) => {
    act(() =>
      backend.audio.emitTransport({
        trackId,
        status: "paused",
        positionSamples: 0,
        driver: "chase",
      }),
    );
    await settle();
  };
  await select(second);
  await chase(second);
  disk.rates.set(A, 44_100);
  disk.write(A, 60);
  await select(first);
  expect(trackLength(first)?.sampleRate).toBe(44_100);
  expect(loads().at(-1)).toEqual(["edit", first, (60 * 44_100) / RATE]);
  // The engine still has the version before, and may play it at any moment.
  disk.rates.set(A, RATE);
  disk.write(A, 60);
  const before = loads().length;
  act(() => forgetMedia(A));
  await settle();
  expect(loads().slice(before)).toEqual([]);
  expect(transport.getState().sampleRate).toBe(44_100);
});

test("a track chosen under a chase has its changed file's length at once", async () => {
  const { backend, disk, first, second, select, loads, transport } = await opened([A, B]);
  const emit = async (trackId: string, driver: "chase" | "app") => {
    act(() =>
      backend.audio.emitTransport({ trackId, status: "paused", positionSamples: 0, driver }),
    );
    await settle();
  };
  await select(second);
  await emit(second, "chase");
  disk.write(A, 90);
  await select(first);
  expect(loads().at(-1)).toEqual(["edit", first, 90]);
  expect(trackLength(first)?.frames).toBe(90 * RATE);
  expect(transport.getState().driver).toBe("chase");
  expect(backend.audio.stopChasingCount()).toBe(0);
  const before = loads().length;
  await emit(first, "app");
  expect(loads().slice(before)).toEqual([]);
});

test("a pause that loads a file of another sample rate leaves the playhead at its time", async () => {
  const { backend, disk, first, play, transport } = await opened([A, B]);
  play(first);
  disk.rates.set(A, 44_100);
  disk.write(A, 60);
  act(() => forgetMedia(A));
  await settle();
  act(() => transport.pause());
  act(() =>
    backend.audio.emitTransport({
      trackId: first,
      status: "paused",
      positionSamples: 30 * RATE,
    }),
  );
  await settle();
  expect(transport.getState()).toMatchObject({
    sampleRate: 44_100,
    positionSamples: 30 * 44_100,
  });
  expect(backend.audio.sent.filter(([name]) => name === "seek").at(-1)?.[2]).toBe(30 * 44_100);
});

const RATE_PROBLEM = { code: "media", message: "another sample rate" } as const;

/** The engine opened a file of another sample rate than the track has: it cannot play it. */
function refuse({ backend, first }: Show) {
  act(() => {
    backend.audio.setStatus({ mediaProblem: RATE_PROBLEM });
    backend.audio.emitTransport({ trackId: first, status: "stopped", positionSamples: 0 });
  });
}

test("a play while the chosen track's changed file is read again is not lost", async () => {
  const { backend, disk, first, second, select, heard, loads, transport } = await opened([A, B]);
  await select(second);
  disk.write(A, 90);
  const release = backend.holdAnalyses();
  await select(first);
  expect(trackLength(first)?.frames).toBe(60 * RATE);
  act(() => transport.play());
  expect(transport.getState().status).toBe("starting");
  heard(first);
  const before = loads().length;
  release();
  await settle();
  expect(transport.getState().status).toBe("playing");
  expect(loads().slice(before)).toEqual([["edit", first, 90]]);
  expect(trackLength(first)?.frames).toBe(90 * RATE);
});

test("a play the engine refuses for the file's new sample rate starts once that is read", async () => {
  const show = await opened([A, B]);
  const { backend, disk, first, second, select, transport } = show;
  await select(second);
  disk.rates.set(A, 44_100);
  disk.write(A, 60);
  const release = backend.holdAnalyses();
  await select(first);
  act(() => transport.seek(10 * RATE));
  act(() => transport.play());
  refuse(show);
  // Still shown as starting, so that Pause can take it back.
  expect(transport.getState().status).toBe("starting");
  release();
  await settle();
  expect(transport.getState()).toMatchObject({ status: "starting", sampleRate: 44_100 });
  expect(backend.audio.sent.filter(([name]) => name === "edit").at(-1)?.[4]).toEqual({
    positionSamples: 10 * 44_100,
    play: true,
  });
});

test("a play refused in the same breath as the file is told changed starts as well", async () => {
  const show = await opened([A, B]);
  const { backend, disk, first, second, select, transport } = show;
  await select(second);
  disk.rates.set(A, 44_100);
  disk.write(A, 60);
  const tell = backend.audio.setStatus.bind(backend.audio);
  vi.spyOn(backend.audio, "setStatus").mockImplementationOnce((status) =>
    tell({ ...status, mediaProblem: RATE_PROBLEM }),
  );
  act(() => useDocument.getState().selectTrack(first));
  act(() => transport.play());
  await settle();
  expect(backend.audio.sent.filter(([name]) => name === "pause")).toEqual([]);
  expect(transport.getState()).toMatchObject({ status: "starting", sampleRate: 44_100 });
});

test("a refused play that was paused, or whose file is picked again later, does not start", async () => {
  const show = await opened([A, B]);
  const { backend, disk, first, second, select, transport } = show;
  await select(second);
  disk.rates.set(A, 44_100);
  disk.write(A, 60);
  let release = backend.holdAnalyses();
  await select(first);
  act(() => transport.play());
  refuse(show);
  act(() => transport.pause());
  release();
  await settle();
  expect(transport.getState().status).not.toBe("starting");

  await select(second);
  disk.rates.set(A, RATE);
  disk.write(A, 60);
  await select(first);
  await select(second);
  disk.rates.set(A, 44_100);
  disk.write(A, 60);
  disk.broken.add(A);
  release = backend.holdAnalyses();
  await select(first);
  act(() => transport.play());
  refuse(show);
  release();
  await settle();
  // Nothing more to wait for.
  expect(transport.getState().status).toBe("stopped");
  disk.broken.delete(A);
  await pick(show, "Edit", "Choose File…", A);
  expect(trackLength(first)?.sampleRate).toBe(44_100);
  expect(transport.getState().status).toBe("stopped");
});

test("a refused play starts too when the file was written once more before it was read", async () => {
  const show = await opened([A, B]);
  const { backend, disk, first, second, select, transport } = show;
  await select(second);
  disk.rates.set(A, 44_100);
  disk.write(A, 60);
  disk.growing = A;
  const release = backend.holdAnalyses();
  await select(first);
  act(() => transport.play());
  refuse(show);
  const from = backend.audio.sent.length;
  release();
  await settle();
  const sent = backend.audio.sent.slice(from).map(([name]) => name);
  expect(sent.filter((name) => ["load", "edit", "play"].includes(name))).toEqual(["load", "play"]);
  expect(transport.getState()).toMatchObject({ status: "starting", sampleRate: 44_100 });
});

test("a play waiting for a long track's cache goes on when its new length is read first", async () => {
  const { backend, disk, first, second, select, transport } = await opened([A, B]);
  await select(second);
  disk.rates.set(A, 44_100);
  disk.write(A, 60);
  const release = backend.holdAnalyses();
  await select(first);
  act(() => transport.play());
  act(() => backend.audio.setStatus({ preparing: { trackId: first, progress: 0.1 } }));
  release();
  await settle();
  expect(backend.audio.sent.filter(([name]) => name === "edit").at(-1)?.[4]).toMatchObject({
    play: true,
  });
  expect(transport.getState().status).toBe("starting");
});

test("a file put back as it was is seen as changed again", async () => {
  const show = await opened([A, B]);
  show.disk.write(A, 90);
  await pick(show, "Edit", "Choose File…", A);
  expect(trackLength(show.first)?.frames).toBe(90 * RATE);
  await show.select(show.second);
  show.disk.putBack(A, 1, 60);
  await show.select(show.first);
  expect(trackLength(show.first)?.frames).toBe(60 * RATE);
});

test.each([
  { what: "longer", seconds: 90, rate: RATE, at: 30 },
  { what: "as long", seconds: 60, rate: RATE, at: 30 },
  { what: "at another sample rate", seconds: 60, rate: 44_100, at: 30 },
  { what: "shorter than where it stands", seconds: 20, rate: RATE, at: 20 },
  { what: "shorter, at another sample rate", seconds: 20, rate: 44_100, at: 20 },
])("a stopped track keeps its place when its file is picked again, $what", async (now) => {
  const show = await opened([A, B]);
  const { backend, disk, first, transport } = show;
  act(() => transport.seek(30 * RATE));
  disk.write(A, now.seconds);
  disk.rates.set(A, now.rate);
  await pick(show, "Edit", "Choose File…", A);
  expect(trackLength(first)).toEqual({ sampleRate: now.rate, frames: now.seconds * now.rate });
  expect((await backend.audio.status()).files?.[0]?.stamp).toBe("2@1");
  expect(transport.getState()).toMatchObject({
    status: "stopped",
    sampleRate: now.rate,
    positionSamples: now.at * now.rate,
  });
  expect(backend.audio.sent.filter(([name]) => name === "seek").at(-1)?.[2]).toBe(
    now.at * now.rate,
  );
});

test.each([RATE, 44_100])(
  "the place kept between tracks outlives a changed file, %i Hz",
  async (rate) => {
    const { disk, first, second, select, transport } = await opened([A, B]);
    act(() => void updateSection("tracks", { skipToStartOnChange: false }));
    act(() => transport.seek(30 * RATE));
    await select(second);
    disk.write(A, 90);
    disk.rates.set(A, rate);
    await select(first);
    expect(trackLength(first)?.frames).toBe(90 * rate);
    expect(transport.getState()).toMatchObject({ sampleRate: rate, positionSamples: 30 * rate });
  },
);

test.each([90, 60])(
  "the next track plays the version it shows, its file now %i s",
  async (seconds) => {
    const show = await opened([A, B, "/music/c.wav"]);
    const { backend, disk, first, second, play, heard, reads, loads } = show;
    const third = useDocument.getState().document.tracks[2]?.id ?? "";
    play(first);
    disk.write(B, seconds);
    const looks = reads(B);
    const from = backend.audio.sent.length;
    act(() => {
      forgetMedia(B);
      useDocument.getState().setTrackMedia(third, B);
    });
    await settle();
    expect(trackLength(third)?.frames).toBe(seconds * RATE);
    // The engine read the file ahead before it changed, and goes on with that.
    expect(trackLength(second)?.frames).toBe(60 * RATE);
    const before = loads().length;
    act(() => backend.audio.goOn());
    await settle();
    heard(second);
    await settle();
    expect(trackLength(second)?.frames).toBe(60 * RATE);
    expect(show.nexts(from).filter((next) => (next as EngineTrack | null)?.id === second)).toEqual(
      [],
    );
    expect(loads().slice(before)).toEqual([]);
    heard(second, "paused");
    await settle();
    expect(loads().slice(before)).toEqual([["load", second, seconds]]);
    expect(trackLength(second)?.frames).toBe(seconds * RATE);
    expect((await backend.audio.status()).files?.[0]?.stamp).toBe("2@1");
    expect(reads(B)).toBe(looks + 1);
  },
);

test("a next track that kept its version has the changed file once it is chosen", async () => {
  const { disk, first, second, play, select, loads } = await opened([A, B]);
  play(first);
  disk.write(B, 90);
  act(() => forgetMedia(B));
  await settle();
  expect(trackLength(second)?.frames).toBe(60 * RATE);
  await select(second);
  expect(trackLength(second)?.frames).toBe(90 * RATE);
  expect(loads().at(-1)).toEqual(["load", second, 90]);
});

test.each([RATE, 44_100])(
  "a file changed twice is followed again when Media 2 is picked again, %i Hz",
  async (rate) => {
    const show = await opened([A, B], SONG);
    const { backend, disk, first, second, select, transport } = show;
    await select(second);
    disk.write(A, 90);
    await select(first);
    expect(trackLength(first)?.frames).toBe(90 * RATE);
    disk.rates.set(A, rate);
    disk.write(A, 30);
    disk.write(SONG, 30);
    await pickMedia2(show, SONG);
    expect((await backend.audio.status()).files?.[0]?.stamp).toBe("3@1");
    expect(trackLength(first)).toEqual({ sampleRate: rate, frames: 30 * rate });
    act(() => transport.play());
    expect(transport.getState()).toMatchObject({ status: "starting", sampleRate: rate });
  },
);

test("the next track's file changed twice is followed again when a file is picked", async () => {
  const show = await opened([A, B]);
  const { backend, disk, first, second, select } = show;
  await select(second);
  disk.write(B, 90);
  await select(first);
  expect(trackLength(second)?.frames).toBe(90 * RATE);
  disk.write(B, 30);
  disk.write(A, 70);
  await pick(show, "Edit", "Choose File…", A);
  expect((await backend.audio.status()).nextFile?.stamp).toBe("3@1");
  expect(trackLength(second)?.frames).toBe(30 * RATE);
});

test("a file written on and on is read once more for each pick, not without end", async () => {
  const show = await opened([A, B], SONG);
  const { disk, first, second, select, reads } = show;
  await select(second);
  disk.write(A, 60);
  disk.growing = A;
  await select(first);
  await settle();
  const looks = reads(A);
  await pickMedia2(show, SONG);
  await settle();
  await settle();
  expect(reads(A)).toBeLessThanOrEqual(looks + 1);
});

test.each([RATE, 44_100])(
  "the place kept between tracks may lie past the old end of a longer file, %i Hz",
  async (rate) => {
    const { disk, first, second, select, transport } = await opened([A, B]);
    act(() => void updateSection("tracks", { skipToStartOnChange: false }));
    disk.write(B, 120);
    await select(second);
    await select(first);
    await select(second);
    act(() => transport.seek(80 * RATE));
    disk.write(A, 90);
    disk.rates.set(A, rate);
    await select(first);
    expect(transport.getState()).toMatchObject({ sampleRate: rate, positionSamples: 80 * rate });
  },
);

test("a place the user moved from is not brought back by a longer file", async () => {
  const show = await opened([A, B]);
  const { disk, first, second, select, transport } = show;
  act(() => void updateSection("tracks", { skipToStartOnChange: false }));
  disk.write(B, 120);
  await select(second);
  await select(first);
  await select(second);
  act(() => transport.seek(80 * RATE));
  await select(first);
  expect(transport.getState().positionSamples).toBe(60 * RATE);
  act(() => transport.seek(10 * RATE));
  act(() => transport.seek(60 * RATE));
  disk.write(A, 90);
  await pick(show, "Edit", "Choose File…", A);
  expect(transport.getState().positionSamples).toBe(60 * RATE);
});

test.each([
  { what: "past the new end stands there", at: 30, to: 20, status: "stopped", plays: 0 },
  { what: "at the old end starts over", at: 60, to: 0, status: "starting", plays: 1 },
])("a refused play $what", async ({ at, to, status, plays }) => {
  const show = await opened([A, B]);
  const { backend, disk, first, second, select, transport } = show;
  await select(second);
  disk.rates.set(A, 44_100);
  disk.write(A, 20);
  const release = backend.holdAnalyses();
  await select(first);
  act(() => transport.seek(at * RATE));
  act(() => transport.play());
  refuse(show);
  const from = backend.audio.sent.length;
  release();
  await settle();
  const sent = backend.audio.sent.slice(from);
  expect(transport.getState()).toMatchObject({ status, positionSamples: to * 44_100 });
  expect(
    sent.filter(([name, , , , resume]) => {
      return name === "play" || (name === "edit" && (resume as { play?: boolean })?.play);
    }),
  ).toHaveLength(plays);
});
