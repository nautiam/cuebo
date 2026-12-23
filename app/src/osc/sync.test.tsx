import { act, waitFor } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { MemoryAudio, MemoryBackend } from "../backend/memory";
import type { ProjectDocument } from "../backend/port";
import { useDocument } from "../document/store";
import { openApp, sampleProject } from "../test/app";
import { cueOf } from "../test/cues";
import { createEngineTransport } from "../transport/engine";

class OscBackend extends MemoryBackend {
  override readonly audio: MemoryAudio = new MemoryAudio();
}

class FakeResizeObserver {
  observe() {}
  unobserve() {}
  disconnect() {}
}

beforeEach(() => {
  vi.stubGlobal("ResizeObserver", FakeResizeObserver);
});

const store = () => useDocument.getState();

function project(): ProjectDocument {
  const base = sampleProject(["/m/a.wav", "/m/b.wav"]);
  return {
    ...base,
    cues: [
      cueOf(base, "a1", 30, 0, { osc: "/a/one" }),
      cueOf(base, "a2", 60, 1, { osc: "/a/{CueID}", number: "7" }),
      cueOf(base, "b1", 15, 0, { osc: "/b/one" }, 1),
    ],
  };
}

async function open() {
  const backend = new OscBackend();
  const doc = project();
  const app = await openApp(
    doc,
    backend,
    createEngineTransport(backend.audio, () => 0),
  );
  const [first, second] = doc.tracks.map((track) => track.id) as [string, string];
  // The audio of both tracks is read, so that each has a length and a rate.
  await waitFor(() => {
    expect(backend.audio.oscEvents.get(first)).toBeDefined();
    expect(backend.audio.oscEvents.get(second)).toBeDefined();
  });
  return { ...app, backend, audio: backend.audio, first, second };
}

const texts = (audio: MemoryAudio, id: string) =>
  audio.oscEvents.get(id)?.map((event) => event.text);

test("the events of the loaded track and of the next one are sent to the engine", async () => {
  const { audio, first, second } = await open();
  // 30 fps at 48 kHz: 1600 samples a frame.
  expect(audio.oscEvents.get(first)).toEqual([
    { sample: 30 * 1600, dest: 0, text: "/a/one" },
    { sample: 60 * 1600, dest: 0, text: "/a/7" },
  ]);
  expect(audio.oscEvents.get(second)).toEqual([{ sample: 15 * 1600, dest: 0, text: "/b/one" }]);
});

test("a change of a cue, a type or the track sends the new events, once", async () => {
  const { audio, first } = await open();
  const sets = () => audio.oscSets;

  let before = sets();
  act(() => store().setCueOsc("a1", "/a/changed"));
  await waitFor(() => expect(texts(audio, first)).toEqual(["/a/changed", "/a/7"]));
  expect(sets()).toBe(before + 1);

  before = sets();
  act(() => store().moveCues(["a1"], 5, null));
  await waitFor(() => expect(audio.oscEvents.get(first)?.[0]?.sample).toBe(35 * 1600));
  expect(sets()).toBe(before + 1);

  before = sets();
  act(() => store().setCueTypeOsc(store().document.cueTypes[2]?.id ?? "", "/type"));
  act(() =>
    store().addCues([
      { trackId: first, typeId: store().document.cueTypes[2]?.id ?? "", frame: 90 },
    ]),
  );
  await waitFor(() => expect(texts(audio, first)).toContain("/type"));

  before = sets();
  act(() =>
    store().setCueTypeShown(store().selectedTrackId, store().document.cueTypes[1]?.id ?? "", false),
  );
  await waitFor(() => expect(texts(audio, first)).not.toContain("/a/7"));
  expect(sets()).toBe(before + 1);

  // The cues keep their place in time: frame 35 of 30 is frame 29 of 25.
  act(() => store().setTrackTiming(first, { frameRate: "25", offsetFrames: 0, preRollSeconds: 0 }));
  await waitFor(() => expect(audio.oscEvents.get(first)?.[0]?.sample).toBe(29 * 1920));
});

test("a play right after a track is selected comes after that track's messages", async () => {
  const { audio, second } = await open();
  const order: string[] = [];
  const setOscEvents = audio.setOscEvents.bind(audio);
  vi.spyOn(audio, "setOscEvents").mockImplementation((id, events) => {
    order.push(`events ${id}`);
    return setOscEvents(id, events);
  });
  vi.spyOn(audio, "play").mockImplementation(() => {
    order.push("play");
  });
  // Two commands of a desk, one right after the other, outside act as they come in.
  audio.emitOscCommand({ command: "trackSelect", track: 2 });
  await new Promise((resolve) => setTimeout(resolve, 0));
  audio.emitOscCommand({ command: "play" });
  expect(order).toEqual([`events ${second}`, "play"]);
});

test("undo sends the events as they were", async () => {
  const { audio, first } = await open();
  act(() => store().setCueOsc("a1", "/a/changed"));
  await waitFor(() => expect(texts(audio, first)?.[0]).toBe("/a/changed"));
  act(() => store().undo());
  await waitFor(() => expect(texts(audio, first)?.[0]).toBe("/a/one"));
  act(() => store().redo());
  await waitFor(() => expect(texts(audio, first)?.[0]).toBe("/a/changed"));
});

test("a change of the visibility mode, and its undo, send the events again", async () => {
  const { audio, first } = await open();
  const type = store().document.cueTypes[1]?.id ?? "";
  act(() => store().setCueTypeShown(first, type, false));
  await waitFor(() => expect(texts(audio, first)).toEqual(["/a/one"]));
  // The other track shows the type, so in project mode it shows everywhere.
  act(() => store().setCueTypeVisibility("project"));
  await waitFor(() => expect(texts(audio, first)).toEqual(["/a/one", "/a/7"]));
  act(() => store().undo());
  await waitFor(() => expect(texts(audio, first)).toEqual(["/a/one"]));
  act(() => store().redo());
  await waitFor(() => expect(texts(audio, first)).toEqual(["/a/one", "/a/7"]));
});

test("nothing is sent when nothing that matters changed", async () => {
  const { audio, first } = await open();
  await new Promise((resolve) => setTimeout(resolve, 20));
  const before = audio.oscSets;
  act(() => store().selectCues(["a1"]));
  act(() => store().updateCue("a1", { label: "a label" }));
  act(() => store().setCueCommand("a1", "a command"));
  await new Promise((resolve) => setTimeout(resolve, 20));
  // A label and a command are in no message of this project.
  expect(audio.oscSets).toBe(before);
  expect(texts(audio, first)).toEqual(["/a/one", "/a/7"]);
});

test("a name in braces follows the cue it is in", async () => {
  const { audio, first } = await open();
  act(() => store().updateCue("a2", { number: "9" }));
  await waitFor(() => expect(texts(audio, first)).toEqual(["/a/one", "/a/9"]));
});

test("a message that does not read is not sent, and the next one still is", async () => {
  const { audio, first } = await open();
  act(() => store().setCueOsc("a1", "/a 1,5"));
  await waitFor(() => expect(texts(audio, first)).toEqual(["/a/7"]));
});

test("choosing the next track sends its events again, for the engine loads it afresh", async () => {
  const { audio, second } = await open();
  const before = audio.oscSets;
  act(() => store().selectTrack(second));
  await waitFor(() => expect(audio.oscSets).toBeGreaterThan(before));
  expect(texts(audio, second)).toEqual(["/b/one"]);
});

test("a failing engine call is logged and nothing more", async () => {
  const backend = new OscBackend();
  const logged = vi.spyOn(console, "error").mockImplementation(() => {});
  backend.audio.setOscEvents = async () => {
    throw new Error("ipc down");
  };
  await openApp(
    project(),
    backend,
    createEngineTransport(backend.audio, () => 0),
  );
  await waitFor(() => expect(logged).toHaveBeenCalled());
  logged.mockRestore();
});

test("without an engine nothing is asked of it", async () => {
  const backend = new MemoryBackend();
  await openApp(project(), backend);
  expect(backend.audio).toBeNull();
});
