import { act, fireEvent, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { MemoryAudio, MemoryBackend } from "../backend/memory";
import type { ProjectDocument } from "../backend/port";
import { useDocument } from "../document/store";
import { useSession } from "../project/session";
import { useSettings } from "../settings/store";
import { resetShowMode, setShowMode } from "../show/showMode";
import { openApp, sampleProject } from "../test/app";
import { cueOf } from "../test/cues";
import { createMockTransport } from "../transport/mock";
import { SAVE_VOLUME_AFTER_MS, useLiveVolume } from "../transport/volume";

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

afterEach(() => {
  vi.useRealTimers();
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

const savedVolume = () => useSettings.getState().settings.audioOutput.volumeDb;
const overlay = () => useSettings.getState().settings.video.notesOverlay.enabled;
const engineVolume = (backend: OscBackend) => {
  const [, levels] = backend.audio.sent.filter(([name]) => name === "levels").at(-1) ?? [];
  return (levels as { volumeDb: number } | undefined)?.volumeDb;
};

test("volumeSet and volumeAdjust move OUT, which shows a fraction, in Show Mode too", async () => {
  const { backend, send } = await open();
  await act(() => setShowMode(true));
  vi.useFakeTimers();
  send({ command: "volumeSet", value: 128 });
  expect(engineVolume(backend)).toBeCloseTo(-29.88, 2);
  expect(screen.getByText("-29.9 dB")).toBeTruthy();
  send({ command: "volumeAdjust", value: 127 });
  expect(engineVolume(backend)).toBe(0);
  expect(screen.getByText("0 dB")).toBeTruthy();
  send({ command: "volumeSet", value: 0 });
  expect(screen.getByText("Off")).toBeTruthy();
  expect(savedVolume()).toBe(0);
  act(() => vi.advanceTimersByTime(SAVE_VOLUME_AFTER_MS));
  expect(savedVolume()).toBe(-60);
  send({ command: "volumeSet" });
  send({ command: "volumeAdjust", value: Number.NaN });
  expect(engineVolume(backend)).toBe(-60);
});

test("the slider and OSC share OUT: the last one wins and the file gets what the engine has", async () => {
  const { backend, send } = await open();
  vi.useFakeTimers();
  const slider = screen.getByLabelText("Music volume");
  fireEvent.change(slider, { target: { value: "-10" } });
  send({ command: "volumeSet", value: 128 });
  fireEvent.pointerUp(slider);
  expect(savedVolume()).toBe(engineVolume(backend));
  expect(savedVolume()).toBeCloseTo(-29.88, 2);
  send({ command: "volumeSet", value: 255 });
  fireEvent.change(slider, { target: { value: "-20" } });
  expect(engineVolume(backend)).toBe(-20);
  act(() => vi.advanceTimersByTime(SAVE_VOLUME_AFTER_MS));
  fireEvent.pointerUp(slider);
  expect(savedVolume()).toBe(-20);
  expect(useLiveVolume.getState().db).toBeNull();
});

test("labelShow and labelHide switch the Notes Overlay", async () => {
  const { send } = await open();
  expect(overlay()).toBe(false);
  send({ command: "labelShow" });
  expect(overlay()).toBe(true);
  send({ command: "labelShow" });
  expect(overlay()).toBe(true);
  send({ command: "labelHide" });
  expect(overlay()).toBe(false);
});

test("projectSave saves to the project's file, in Show Mode too, without asking", async () => {
  const { backend, send } = await open();
  await act(() => setShowMode(true));
  const save = vi.spyOn(backend, "saveProject");
  const ask = vi.spyOn(backend, "pickProjectSavePath");
  await act(async () => send({ command: "projectSave" }));
  expect(save).toHaveBeenCalledTimes(1);
  expect(save.mock.calls[0]?.[0]).toBe("/shows/a.cuebo");
  expect(ask).not.toHaveBeenCalled();
});

test("projectSave with no file, as for a backup just opened, writes nothing and says so", async () => {
  const { backend, send } = await open();
  act(() => useSession.setState({ path: null, backupOf: "a 2026-12-17" }));
  const save = vi.spyOn(backend, "saveProject");
  const ask = vi.spyOn(backend, "pickProjectSavePath");
  send({ command: "projectSave" });
  expect(save).not.toHaveBeenCalled();
  expect(ask).not.toHaveBeenCalled();
  expect(notice()).toMatchObject({ key: "osc.saveNoFile" });
});

test("projectSave over a file changed outside Cuebo writes nothing and says so", async () => {
  const { backend, send } = await open();
  backend.seedProject("/shows/a.cuebo", sampleProject([]));
  await act(async () => send({ command: "projectSave" }));
  await waitFor(() => expect(notice()).toMatchObject({ kind: "save", error: { code: "changed" } }));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect((await backend.openProject("/shows/a.cuebo")).project.tracks).toHaveLength(0);
});

test("projectSave while a save is being written writes nothing more and says so", async () => {
  const { backend, services, send } = await open();
  let finish = () => {};
  const save = vi.spyOn(backend, "saveProject").mockImplementationOnce(
    () =>
      new Promise<string>((resolve) => {
        finish = () => resolve("1");
      }),
  );
  let first: Promise<boolean> | undefined;
  act(() => {
    first = services.lifecycle.save();
  });
  send({ command: "projectSave" });
  expect(save).toHaveBeenCalledTimes(1);
  expect(notice()).toMatchObject({ key: "osc.saveBusy" });
  await act(async () => {
    finish();
    await first;
  });
  await act(async () => send({ command: "projectSave" }));
  expect(save).toHaveBeenCalledTimes(2);
});
