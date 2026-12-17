import { act, waitFor } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { MemoryAudio, MemoryBackend } from "../backend/memory";
import type { ProjectDocument } from "../backend/port";
import { useDocument } from "../document/store";
import { useSession } from "../project/session";
import { resetShowMode, setShowMode } from "../show/showMode";
import { openApp, sampleProject } from "../test/app";
import { cueOf } from "../test/cues";
import { createMockTransport } from "../transport/mock";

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
  resetShowMode();
});

function project(): ProjectDocument {
  const base = sampleProject(["/m/a.wav", "/m/b.wav"]);
  const tracks = base.tracks.map((track, i) => ({
    ...track,
    name: i === 0 ? "Opening" : "Finale",
  }));
  return {
    ...base,
    tracks,
    cues: [
      cueOf(base, "c1", 30, 0, { number: "5", label: "Intro" }),
      cueOf(base, "c2", 60, 1, { number: "7", label: "Chorus" }),
      cueOf(base, "c3", 90, 0, { number: null, label: "Outro" }),
      cueOf(base, "d1", 45, 0, { number: "1", label: "Other" }, 1),
    ],
  };
}

async function open() {
  const backend = new OscBackend();
  const transport = createMockTransport(() => 0);
  const app = await openApp(project(), backend, transport);
  await waitFor(() => expect(transport.getState().sampleRate).toBe(48000));
  const [first, second] = useDocument.getState().document.tracks.map((track) => track.id) as [
    string,
    string,
  ];
  const send = (command: Parameters<MemoryAudio["emitOscCommand"]>[0]) =>
    act(() => backend.audio.emitOscCommand(command));
  return { ...app, backend, transport, send, first, second };
}

const position = (transport: { getState(): { positionSamples: number } }) =>
  transport.getState().positionSamples;
const notice = () => useSession.getState().notice;
const selected = () => useDocument.getState().selectedTrackId;

test("play, pause and playPause run the transport as the key does", async () => {
  const { transport, send } = await open();
  send({ command: "play" });
  expect(transport.getState().status).toBe("playing");
  send({ command: "pause" });
  expect(transport.getState().status).toBe("paused");
  send({ command: "playPause" });
  expect(transport.getState().status).toBe("playing");
  send({ command: "playPause" });
  expect(transport.getState().status).toBe("paused");
});

test("stop pauses and goes back to the start of the track", async () => {
  const { transport, send } = await open();
  send({ command: "play" });
  act(() => transport.seek(48000 * 5));
  send({ command: "stop" });
  expect(transport.getState().status).not.toBe("playing");
  expect(position(transport)).toBe(0);
});

test("goto puts the playhead at a time in seconds, on a frame", async () => {
  const { transport, send } = await open();
  send({ command: "goto", seconds: 2.5 });
  expect(position(transport)).toBe(120000);
  // 1.01 s is 30.3 frames of 30 fps; the playhead lands on the frame.
  send({ command: "goto", seconds: 1.01 });
  expect(position(transport)).toBe(48000);
  send({ command: "goto", seconds: 100000 });
  expect(position(transport)).toBe(transport.getState().sampleRate * 60);
  send({ command: "goto", seconds: -4 });
  expect(position(transport)).toBe(0);
});

test("a goto without a number, or with one that is not, does nothing", async () => {
  const { transport, send } = await open();
  send({ command: "goto", seconds: 2 });
  const before = position(transport);
  send({ command: "goto" });
  send({ command: "goto", seconds: Number.NaN });
  expect(position(transport)).toBe(before);
});

test("cueNext and cuePrev go from cue to cue of the selected track", async () => {
  const { transport, send } = await open();
  send({ command: "cueNext" });
  expect(position(transport)).toBe(30 * 1600);
  send({ command: "cueNext" });
  expect(position(transport)).toBe(60 * 1600);
  send({ command: "cuePrev" });
  expect(position(transport)).toBe(30 * 1600);
});

test("cueGoto finds a cue by its number first, then by its label", async () => {
  const { transport, send } = await open();
  send({ command: "cueGoto", cue: "7" });
  expect(position(transport)).toBe(60 * 1600);
  expect(useDocument.getState().selectedCueIds).toEqual(["c2"]);
  send({ command: "cueGoto", cue: "intro" });
  expect(position(transport)).toBe(30 * 1600);
  // A number may come as a float: 5.0 is cue 5.
  send({ command: "cueGoto", cue: "5.0" });
  expect(position(transport)).toBe(30 * 1600);
  send({ command: "cueGoto", cue: "Outro" });
  expect(position(transport)).toBe(90 * 1600);
  expect(notice()).toBeNull();
});

test("a number wins over a label that is the same text", async () => {
  const { transport, send } = await open();
  act(() => useDocument.getState().updateCue("c3", { label: "7" }));
  send({ command: "cueGoto", cue: "7" });
  expect(position(transport)).toBe(60 * 1600);
});

test("cueGoto looks only at the selected track, and says when it finds nothing", async () => {
  const { transport, send } = await open();
  send({ command: "cueGoto", cue: "Other" });
  expect(position(transport)).toBe(0);
  expect(notice()).toEqual({ kind: "info", key: "osc.cueNotFound", values: { cue: "Other" } });
  useSession.setState({ notice: null });
  send({ command: "cueGoto", cue: "99" });
  expect(notice()).toEqual({ kind: "info", key: "osc.cueNotFound", values: { cue: "99" } });
  useSession.setState({ notice: null });
  send({ command: "cueGoto" });
  expect(notice()).toBeNull();
});

test("a cue of a hidden type is not found, as it is not in the list", async () => {
  const { transport, send } = await open();
  act(() => {
    const type = useDocument.getState().document.cueTypes[1];
    if (type)
      useDocument
        .getState()
        .setCueTypeShown(useDocument.getState().selectedTrackId, type.id, false);
  });
  send({ command: "cueGoto", cue: "7" });
  expect(position(transport)).toBe(0);
  expect(notice()).toMatchObject({ key: "osc.cueNotFound" });
});

test("trackSelect takes a number from 1 or a name", async () => {
  const { send, first, second } = await open();
  send({ command: "trackSelect", track: 2 });
  expect(selected()).toBe(second);
  send({ command: "trackSelect", track: "1" });
  expect(selected()).toBe(first);
  send({ command: "trackSelect", track: "finale" });
  expect(selected()).toBe(second);
  send({ command: "trackSelect", track: "Opening" });
  expect(selected()).toBe(first);
});

test("a track that is not there is told, and the selection stays", async () => {
  const { send, first } = await open();
  send({ command: "trackSelect", track: 9 });
  expect(selected()).toBe(first);
  expect(notice()).toEqual({ kind: "info", key: "osc.trackNotFound", values: { track: "9" } });
  useSession.setState({ notice: null });
  send({ command: "trackSelect", track: "Nobody" });
  expect(notice()).toEqual({ kind: "info", key: "osc.trackNotFound", values: { track: "Nobody" } });
  useSession.setState({ notice: null });
  send({ command: "trackSelect", track: 0 });
  expect(notice()).toMatchObject({ key: "osc.trackNotFound" });
});

test("trackNext and trackPrev go to the neighbours and stop at the ends", async () => {
  const { send, first, second } = await open();
  send({ command: "trackNext" });
  expect(selected()).toBe(second);
  send({ command: "trackNext" });
  expect(selected()).toBe(second);
  send({ command: "trackPrev" });
  expect(selected()).toBe(first);
  send({ command: "trackPrev" });
  expect(selected()).toBe(first);
});

test("stopChasing tells the transport to leave the chase", async () => {
  const { transport, send } = await open();
  const stop = vi.spyOn(transport, "stopChasing");
  send({ command: "stopChasing" });
  expect(stop).toHaveBeenCalledTimes(1);
});

test("a command that is not known does nothing", async () => {
  const { transport, send } = await open();
  const before = { ...transport.getState() };
  send({ command: "deleteEverything" });
  send({ command: "showMode" });
  send({ command: "" });
  expect(transport.getState()).toEqual(before);
  expect(useDocument.getState().history.past).toHaveLength(0);
  expect(notice()).toBeNull();
});

test("the commands work while Show Mode is on, and change nothing in the project", async () => {
  const { transport, send } = await open();
  await act(() => setShowMode(true));
  send({ command: "cueGoto", cue: "7" });
  expect(position(transport)).toBe(60 * 1600);
  send({ command: "play" });
  expect(transport.getState().status).toBe("playing");
  send({ command: "trackNext" });
  expect(useDocument.getState().history.past).toHaveLength(0);
});

test("with no project open the commands wait", async () => {
  const { transport, send } = await open();
  act(() => useSession.setState({ screen: "start" }));
  send({ command: "play" });
  expect(transport.getState().status).not.toBe("playing");
});
