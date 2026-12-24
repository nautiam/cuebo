import { act, screen, within } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { MemoryAudio, MemoryBackend } from "../backend/memory";
import type { EngineTrack, MediaAnalysis } from "../backend/port";
import { useDocument } from "../document/store";
import { useShowMode } from "../show/showMode";
import { openApp, sampleProject } from "../test/app";
import { createTransport } from "../transport";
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

  write(path: string, seconds: number) {
    this.files.set(path, { version: (this.files.get(path)?.version ?? 0) + 1, seconds });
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
    // Heard later, as every event of the engine.
    setTimeout(() => act(() => this.setStatus({ files, nextFile })), 0);
  }

  /** The engine goes on to its next track with the files it read ahead. */
  override emitTransport(state: Parameters<MemoryAudio["emitTransport"]>[0]) {
    super.emitTransport(state);
    if (this.next && state.trackId === this.next.id) this.read(this.next, null, false);
  }

  override load(...args: Parameters<MemoryAudio["load"]>) {
    super.load(...args);
    this.read(args[1], args[2]?.next, true);
  }

  override edit(...args: Parameters<MemoryAudio["edit"]>) {
    super.edit(...args);
    this.read(args[1], args[2]?.next, false);
  }
}

class DiskBackend extends MemoryBackend {
  readonly disk = new Disk();
  override readonly audio: DiskAudio = new DiskAudio(this.disk);

  override async analyzeMedia(...args: Parameters<MemoryBackend["analyzeMedia"]>) {
    const { stamp, seconds } = this.disk.look(args[0]);
    const frames = seconds * RATE;
    const buckets = Math.ceil(frames / 256);
    const analysis: MediaAnalysis = {
      sampleRate: RATE,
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
  return {
    ...app,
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

test("a play before the engine has told plays on, and the pause brings the new length", async () => {
  const { disk, first, second, select, play, heard, reads, loads, transport } = await opened([
    A,
    B,
  ]);
  await select(second);
  disk.write(A, 90);
  act(() => useDocument.getState().selectTrack(first));
  play(first);
  const before = loads().length;
  await settle();
  expect(loads().slice(before)).toEqual([]);
  expect(transport.getState()).toMatchObject({ status: "playing", trackId: first });
  expect(trackLength(first)?.frames).toBe(60 * RATE);
  act(() => transport.pause());
  heard(first, "paused");
  await settle();
  expect(trackLength(first)?.frames).toBe(90 * RATE);
  // The engine has the new music already: it is told the length, and reads nothing again.
  expect(loads().slice(before)).toEqual([["edit", first, 90]]);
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
  expect(loads().slice(before)).toEqual([]);
  expect(transport.getState()).toMatchObject({ status: "playing", trackId: second });
  heard(second, "stopped");
  await settle();
  expect(trackLength(second)?.frames).toBe(90 * RATE);
  expect(loads().slice(before)).toEqual([["edit", second, 90]]);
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
  expect(show.loads().at(-1)).toEqual(["edit", show.first, 90]);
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
