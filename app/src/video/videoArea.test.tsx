import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { MemoryAudio, MemoryBackend } from "../backend/memory";
import {
  type Cue,
  DEFAULT_SETTINGS,
  type MediaRef,
  type MediaSlot,
  type ProjectDocument,
  type VideoSlot,
} from "../backend/port";
import { useDocument } from "../document/store";
import { useUi } from "../panels/ui";
import { useSession } from "../project/session";
import { resetShowMode, setShowMode, useShowMode } from "../show/showMode";
import { openApp, sampleProject } from "../test/app";
import { shownSlot } from "./VideoView";

class FakeResizeObserver {
  observe() {}
  unobserve() {}
  disconnect() {}
}

beforeEach(() => {
  vi.stubGlobal("ResizeObserver", FakeResizeObserver);
  // jsdom has no media playback.
  vi.spyOn(HTMLMediaElement.prototype, "play").mockResolvedValue(undefined);
  vi.spyOn(HTMLMediaElement.prototype, "pause").mockImplementation(() => {});
  resetShowMode();
});

afterEach(() => {
  vi.unstubAllGlobals();
});

const video = (path: string, more: Partial<MediaRef> = {}): MediaRef => ({
  relativePath: null,
  absolutePath: path,
  offsetSeconds: 0,
  hidden: false,
  gainDb: 0,
  muted: false,
  ...more,
});

function project(
  slots: Partial<Record<VideoSlot, MediaRef>>[],
  cues: Partial<Cue>[] = [],
): ProjectDocument {
  const doc = sampleProject(slots.map((_, i) => `/m/${i + 1}.wav`));
  const tracks = doc.tracks.map((track, i) => ({
    ...track,
    media: { ...track.media, aux1: slots[i]?.aux1 ?? null, aux2: slots[i]?.aux2 ?? null },
  }));
  const typeId = doc.cueTypes[0]?.id ?? "";
  return {
    ...doc,
    tracks,
    cues: cues.map((cue, i) => ({
      id: `cue-${i}`,
      trackId: tracks[0]?.id ?? "",
      frame: 0,
      typeId,
      label: "",
      number: null,
      fadeUp: null,
      fadeDown: null,
      fadeToNext: false,
      note: "",
      trigger: null,
      osc: "",
      command: "",
      ...cue,
    })),
  };
}

const trackId = (index: number) => useDocument.getState().document.tracks[index]?.id ?? "";
const shownVideo = () => screen.queryByTestId("video-view") as HTMLVideoElement | null;

async function open(doc: ProjectDocument, backend = new MemoryBackend()) {
  const app = await openApp(doc, backend);
  return { ...app, backend };
}

test("the selected track's video is shown, and a change of track changes its source", async () => {
  const { backend } = await open(
    project([{ aux1: video("/v/one.mp4") }, { aux1: video("/v/two.mp4") }]),
  );
  act(() => useDocument.getState().selectTrack(trackId(0)));
  await waitFor(() => expect(shownVideo()?.getAttribute("src")).toContain(`/${trackId(0)}/aux1`));
  expect(backend.servedVideo(trackId(0), "aux1")).toBe("/v/one.mp4");
  expect(shownVideo()?.muted).toBe(true);
  act(() => useDocument.getState().selectTrack(trackId(1)));
  await waitFor(() => expect(shownVideo()?.getAttribute("src")).toContain(`/${trackId(1)}/aux1`));
  expect(backend.servedVideo(trackId(1), "aux1")).toBe("/v/two.mp4");
});

test("a track without a shown video keeps the lower panel as it was", async () => {
  await open(project([{ aux1: video("/v/one.mp4", { hidden: true }) }, {}]));
  act(() => useDocument.getState().selectTrack(trackId(0)));
  expect(shownVideo()).toBeNull();
  act(() => useDocument.getState().selectTrack(trackId(1)));
  expect(shownVideo()).toBeNull();
  expect(screen.queryByTestId("video-area")).toBeNull();
});

test("with Video 1 hidden, Video 2 is shown", async () => {
  await open(
    project([{ aux1: video("/v/one.mp4", { hidden: true }), aux2: video("/v/two.webm") }]),
  );
  act(() => useDocument.getState().selectTrack(trackId(0)));
  await waitFor(() => expect(shownVideo()?.getAttribute("src")).toContain("/aux2"));
});

test("removing a video stops serving it", async () => {
  const { backend } = await open(project([{ aux1: video("/v/one.mp4") }]));
  act(() => useDocument.getState().selectTrack(trackId(0)));
  await waitFor(() => expect(backend.servedVideo(trackId(0), "aux1")).toBe("/v/one.mp4"));
  act(() => useDocument.getState().setVideoSlot(trackId(0), "aux1", null));
  await waitFor(() => expect(backend.servedVideo(trackId(0), "aux1")).toBeNull());
  expect(shownVideo()).toBeNull();
});

test("a video that cannot play says so, and the transport is left alone", async () => {
  const { services } = await open(project([{ aux1: video("/v/broken.mov") }]));
  act(() => useDocument.getState().selectTrack(trackId(0)));
  await waitFor(() => expect(shownVideo()).not.toBeNull());
  const before = services.transport.getState();
  fireEvent.error(shownVideo() as HTMLVideoElement);
  expect(screen.getByRole("alert").textContent).toBe("Cannot play this video: broken.mov");
  expect(services.transport.getState()).toEqual(before);
});

test("the Notes Overlay shows the note of the cue just passed over the video", async () => {
  const backend = new MemoryBackend();
  await backend.saveSettings({
    ...structuredClone(DEFAULT_SETTINGS),
    video: {
      ...structuredClone(DEFAULT_SETTINGS.video),
      notesOverlay: { ...DEFAULT_SETTINGS.video.notesOverlay, enabled: true },
    },
  });
  await open(
    project([{ aux1: video("/v/one.mp4") }], [{ frame: 0, number: "4", note: "Go on stage" }]),
    backend,
  );
  act(() => useDocument.getState().selectTrack(trackId(0)));
  await waitFor(() => expect(shownVideo()).not.toBeNull());
  expect(screen.getByTestId("notes-overlay-text").textContent).toBe("4 Go on stage");
});

test("without the Notes Overlay switched on, no note is drawn", async () => {
  await open(project([{ aux1: video("/v/one.mp4") }], [{ frame: 0, note: "Go" }]));
  act(() => useDocument.getState().selectTrack(trackId(0)));
  await waitFor(() => expect(shownVideo()).not.toBeNull());
  expect(screen.queryByTestId("notes-overlay-text")).toBeNull();
});

async function editTrack(doc: ProjectDocument, backend = new MemoryBackend()) {
  const app = await open(doc, backend);
  act(() => useUi.setState({ trackDialog: { kind: "edit", trackId: trackId(0) } }));
  const dialog = within(await screen.findByRole("dialog", { name: "Edit Track" }));
  const slot = (n: 1 | 2) => within(dialog.getByRole("group", { name: `Media ${n + 1}` }));
  return { ...app, dialog, slot };
}

const media = (slot: MediaSlot) => useDocument.getState().document.tracks[0]?.media[slot] ?? null;

test("the track dialog sets, offsets, hides and removes a video, all in one undo step", async () => {
  const backend = new MemoryBackend();
  backend.queuePick("/v/one.mp4");
  const { user, dialog, slot } = await editTrack(project([{}]), backend);
  await user.click(slot(1).getByRole("button", { name: "Choose a file for Media 2" }));
  expect(slot(1).getByText("one.mp4")).toBeTruthy();
  const offset = slot(1).getByRole("textbox", { name: "Offset (seconds)" });
  await user.clear(offset);
  await user.type(offset, "-2.5");
  await user.click(slot(1).getByRole("checkbox", { name: "Show" }));
  const before = useDocument.getState().history.past.length;
  await user.click(dialog.getByRole("button", { name: "Done" }));
  expect(media("aux1")).toMatchObject({
    absolutePath: "/v/one.mp4",
    offsetSeconds: -2.5,
    hidden: true,
  });
  expect(useDocument.getState().history.past.length).toBe(before + 1);

  act(() => useUi.setState({ trackDialog: { kind: "edit", trackId: trackId(0) } }));
  const again = within(await screen.findByRole("dialog", { name: "Edit Track" }));
  const first = within(again.getByRole("group", { name: "Media 2" }));
  expect((first.getByRole("textbox", { name: "Offset (seconds)" }) as HTMLInputElement).value).toBe(
    "-2.5",
  );
  await user.click(first.getByRole("button", { name: "Remove Media 2" }));
  await user.click(again.getByRole("button", { name: "Done" }));
  expect(media("aux1")).toBeNull();
});

test("picking again the very file that was not found trusts it, as relinking does", async () => {
  const backend = new MemoryBackend();
  backend.markMediaMissing("/v/one.mp4");
  const { user, dialog, slot } = await editTrack(project([{ aux1: video("/v/one.mp4") }]), backend);
  expect(useSession.getState().unverifiedPaths).toContain("/v/one.mp4");
  backend.queuePick("/v/one.mp4");
  await user.click(slot(1).getByRole("button", { name: "Choose a file for Media 2" }));
  await user.click(dialog.getByRole("button", { name: "Done" }));
  expect(useSession.getState().unverifiedPaths).not.toContain("/v/one.mp4");
});

test("Done on a video that was not found and not picked again leaves it not found", async () => {
  const backend = new MemoryBackend();
  backend.markMediaMissing("/v/one.mp4");
  const { user, dialog } = await editTrack(project([{ aux1: video("/v/one.mp4") }]), backend);
  await user.click(dialog.getByRole("button", { name: "Done" }));
  expect(useSession.getState().unverifiedPaths).toContain("/v/one.mp4");
});

test("an offset past an hour is held at 3600 either way, and a broken one is refused", async () => {
  const { user, dialog, slot } = await editTrack(project([{ aux1: video("/v/one.mp4") }]));
  const offset = slot(1).getByRole("textbox", { name: "Offset (seconds)" });
  await user.clear(offset);
  await user.type(offset, "5000");
  await user.click(dialog.getByRole("button", { name: "Done" }));
  expect(media("aux1")?.offsetSeconds).toBe(3600);

  act(() => useUi.setState({ trackDialog: { kind: "edit", trackId: trackId(0) } }));
  const again = within(await screen.findByRole("dialog", { name: "Edit Track" }));
  const field = within(again.getByRole("group", { name: "Media 2" })).getByRole("textbox", {
    name: "Offset (seconds)",
  });
  await user.clear(field);
  await user.type(field, "-9999.75");
  await user.click(again.getByRole("button", { name: "Done" }));
  expect(media("aux1")?.offsetSeconds).toBe(-3600);

  act(() => useUi.setState({ trackDialog: { kind: "edit", trackId: trackId(0) } }));
  const third = within(await screen.findByRole("dialog", { name: "Edit Track" }));
  const broken = within(third.getByRole("group", { name: "Media 2" })).getByRole("textbox", {
    name: "Offset (seconds)",
  });
  await user.clear(broken);
  await user.type(broken, "1.2.3");
  expect(broken.getAttribute("aria-invalid")).toBe("true");
  expect((third.getByRole("button", { name: "Done" }) as HTMLButtonElement).disabled).toBe(true);
});

test("Show Mode locks the video rows of the track dialog", async () => {
  await open(project([{ aux1: video("/v/one.mp4") }]));
  await act(() => setShowMode(true));
  act(() => useUi.setState({ trackDialog: { kind: "edit", trackId: trackId(0) } }));
  const dialog = within(await screen.findByRole("dialog", { name: "Edit Track" }));
  for (const n of [1, 2]) {
    const slot = within(dialog.getByRole("group", { name: `Media ${n + 1}` }));
    for (const control of [
      ...slot.queryAllByRole("button"),
      ...slot.queryAllByRole("textbox"),
      ...slot.queryAllByRole("slider"),
    ]) {
      expect((control as HTMLButtonElement).disabled, `${n} ${control.outerHTML}`).toBe(true);
    }
    for (const box of slot.queryAllByRole("checkbox")) {
      expect((box as HTMLInputElement).disabled).toBe(true);
    }
  }
});

test("a missing video is offered for relinking, and relinking keeps its offset and hiding", async () => {
  const backend = new MemoryBackend();
  backend.markMediaMissing("/v/gone.mp4");
  await open(
    project([{ aux1: video("/v/gone.mp4", { offsetSeconds: -2.5, hidden: true }) }]),
    backend,
  );
  expect(useSession.getState().unverifiedPaths).toContain("/v/gone.mp4");
  // A path that was not found is never handed to the shell.
  expect(backend.servedVideo(trackId(0), "aux1")).toBeNull();
  const name = useDocument.getState().document.tracks[0]?.name ?? "";
  fireEvent.click(screen.getByRole("button", { name: `Locate the missing files for ${name}` }));
  const dialog = within(await screen.findByRole("dialog"));
  expect(dialog.getByText("/v/gone.mp4")).toBeTruthy();
  backend.queuePick("/v/found.mp4");
  fireEvent.click(dialog.getByRole("button", { name: "Locate Media 2…" }));
  await waitFor(() => expect(media("aux1")?.absolutePath).toBe("/v/found.mp4"));
  expect(media("aux1")).toMatchObject({ offsetSeconds: -2.5, hidden: true });
  expect(useSession.getState().unverifiedPaths).not.toContain("/v/found.mp4");
});

test("each step moves the element to where the music is heard, and starts or stops it", async () => {
  const { FIRST_STEP, stepVideo } = await import("./VideoView");
  const element = document.createElement("video");
  const play = vi.mocked(HTMLMediaElement.prototype.play);
  const input = {
    status: "playing" as const,
    positionSamples: 480000,
    sampleRate: 48000,
    heardAtMs: null,
    receivedAtMs: 1000,
  };
  // Paused at 0, the music at 10 s: seek and play.
  const first = stepVideo(element, input, 1000, 2, 100, FIRST_STEP);
  expect(element.currentTime).toBe(8);
  expect(play).toHaveBeenCalled();
  expect(first).toEqual({ memo: { streak: 0, seekAtMs: 1000 }, black: false, idle: false });
  // Before the video's start: black, and it stops.
  const before = stepVideo(element, { ...input, positionSamples: 48000 }, 1000, 2, 100, first.memo);
  expect(before.black).toBe(true);
});

test("Done in Show Mode changes nothing and trusts no path", async () => {
  const backend = new MemoryBackend();
  backend.markMediaMissing("/m/gone.wav");
  const app = await open(project([{ aux1: video("/v/one.mp4") }]), backend);
  // The dialog can be open in Show Mode: turning it on closes dialogs, opening one after does not.
  await act(() => setShowMode(true));
  act(() => useUi.setState({ trackDialog: { kind: "edit", trackId: trackId(0) } }));
  const dialog = within(await screen.findByRole("dialog", { name: "Edit Track" }));
  useSession.setState({ unverifiedPaths: ["/m/gone.wav", "/v/one.mp4"] });
  backend.queuePick("/m/gone.wav");
  // The music's file button is not locked; picking a path the project could not find, then Done.
  const choose = dialog
    .getAllByRole("button", { name: "Choose File…" })
    .find((button) => !(button as HTMLButtonElement).disabled) as HTMLElement;
  await app.user.click(choose);
  const before = useDocument.getState().document;
  await app.user.click(dialog.getByRole("button", { name: "Done" }));
  expect(useDocument.getState().document).toBe(before);
  expect(useSession.getState().unverifiedPaths).toEqual(["/m/gone.wav", "/v/one.mp4"]);
  expect(useShowMode.getState().on).toBe(true);
});

test("closing to the start screen makes the shell forget the served videos, once", async () => {
  const { backend, services } = await open(project([{ aux1: video("/v/one.mp4") }]));
  await waitFor(() => expect(backend.servedVideo(trackId(0), "aux1")).toBe("/v/one.mp4"));
  const clear = vi.spyOn(backend, "clearVideos");
  await act(() => services.lifecycle.closeToStart());
  expect(clear).toHaveBeenCalledTimes(1);
  expect(backend.servedVideo(trackId(0), "aux1")).toBeNull();
  expect(useSession.getState().screen).toBe("start");
});

test("a new project makes the shell forget the served videos", async () => {
  const { backend, services } = await open(project([{ aux1: video("/v/one.mp4") }]));
  const clear = vi.spyOn(backend, "clearVideos");
  await act(() => services.lifecycle.newProject());
  expect(clear).toHaveBeenCalledTimes(1);
  expect(useSession.getState()).toMatchObject({ screen: "project", path: null });
});

test("a failing clear does not stop closing or starting a project", async () => {
  const { backend, services } = await open(project([{ aux1: video("/v/one.mp4") }]));
  const logged = vi.spyOn(console, "error").mockImplementation(() => {});
  vi.spyOn(backend, "clearVideos").mockRejectedValue({ code: "io", message: "shell gone" });
  expect(await act(() => services.lifecycle.closeToStart())).toBe(true);
  expect(useSession.getState().screen).toBe("start");
  expect(await act(() => services.lifecycle.newProject())).toBe(true);
  expect(useSession.getState().screen).toBe("project");
  expect(logged).toHaveBeenCalled();
});

test("opening the project again after closing serves its video again, at a new address", async () => {
  const { backend, services } = await open(project([{ aux1: video("/v/one.mp4") }]));
  act(() => useDocument.getState().selectTrack(trackId(0)));
  await waitFor(() => expect(shownVideo()).not.toBeNull());
  const first = shownVideo()?.getAttribute("src");
  const serve = vi.spyOn(backend, "serveVideo");
  await act(() => services.lifecycle.closeToStart());
  await act(() => services.lifecycle.openProject("/shows/a.cuebo"));
  act(() => useDocument.getState().selectTrack(trackId(0)));
  await waitFor(() => expect(shownVideo()?.getAttribute("src")).toBeTruthy());
  expect(serve).toHaveBeenCalledWith(trackId(0), "aux1", "/v/one.mp4");
  expect(shownVideo()?.getAttribute("src")).not.toBe(first);
  expect(backend.servedVideo(trackId(0), "aux1")).toBe("/v/one.mp4");
});

test("Media 2 or 3 holding a sound file is never the video shown", () => {
  const track = (aux1: MediaRef | null, aux2: MediaRef | null) => {
    const [one] = project([{}]).tracks;
    if (!one) throw new Error("no track");
    return { ...one, media: { ...one.media, aux1, aux2 } };
  };
  expect(shownSlot(track(video("/a/click.wav"), video("/v/b.mp4")))).toBe("aux2");
  expect(shownSlot(track(video("/a/click.wav"), video("/a/pad.MP3")))).toBeNull();
  expect(shownSlot(track(video("/v/a.MOV"), video("/v/b.mp4")))).toBe("aux1");
});

test("a sound file in Media 2 is not served to the video window", async () => {
  const backend = new MemoryBackend();
  const serve = vi.spyOn(backend, "serveVideo");
  await open(project([{ aux1: video("/a/click.wav"), aux2: video("/v/b.mp4") }]), backend);
  await waitFor(() => expect(backend.servedVideo(trackId(0), "aux2")).toBe("/v/b.mp4"));
  expect(serve.mock.calls.map(([, slot]) => slot)).toEqual(["aux2"]);
});

test("the track dialog sets the volume and mute of Media 2 and the main volume, in one undo step", async () => {
  const backend = new MemoryBackend();
  backend.queuePick("/a/click.wav");
  const { user, dialog, slot } = await editTrack(project([{}]), backend);
  await user.click(slot(1).getByRole("button", { name: "Choose a file for Media 2" }));
  // A sound file has no picture to show or hide.
  expect(slot(1).queryByRole("checkbox", { name: "Show" })).toBeNull();
  fireEvent.change(slot(1).getByRole("slider", { name: "Volume of Media 2" }), {
    target: { value: "-60" },
  });
  expect(slot(1).getByText("−∞")).toBeTruthy();
  fireEvent.change(slot(1).getByRole("slider", { name: "Volume of Media 2" }), {
    target: { value: "-12.5" },
  });
  expect(slot(1).getByText("−12.5 dB")).toBeTruthy();
  await user.click(slot(1).getByRole("checkbox", { name: "Mute Media 2" }));
  fireEvent.change(dialog.getByRole("slider", { name: "Volume of the main file" }), {
    target: { value: "-3" },
  });
  const before = useDocument.getState().history.past.length;
  await user.click(dialog.getByRole("button", { name: "Done" }));
  expect(media("aux1")).toMatchObject({ absolutePath: "/a/click.wav", gainDb: -12.5, muted: true });
  expect(media("main")?.gainDb).toBe(-3);
  expect(useDocument.getState().history.past.length).toBe(before + 1);
});

class EngineBackend extends MemoryBackend {
  override readonly audio = new MemoryAudio();
}

test("the slot row says when the engine cannot read a file's sound, or is preparing it", async () => {
  const backend = new EngineBackend();
  const { slot } = await editTrack(
    project([{ aux1: video("/v/a.mp4"), aux2: video("/a/b.wav") }]),
    backend,
  );
  act(() =>
    backend.audio.setStatus({
      aux: [
        { state: "failed", reason: "noAudio" },
        { state: "preparing", progress: 0.425 },
      ],
    }),
  );
  expect(await slot(1).findByText("This file has no audio Cuebo can play")).toBeTruthy();
  expect(slot(2).getByText("Preparing… 42%")).toBeTruthy();
  act(() => backend.audio.setStatus({ aux: [{ state: "ready" }, { state: "ready" }] }));
  expect(slot(1).queryByText("This file has no audio Cuebo can play")).toBeNull();
});

test("the slot row says why the engine could not prepare a file", async () => {
  const backend = new EngineBackend();
  const { slot } = await editTrack(project([{ aux1: video("/v/a.mp4") }]), backend);
  for (const [reason, text] of [
    ["unreadable", "Can't open this file. It may have been moved or deleted."],
    ["damaged", "The audio in this file is damaged."],
    ["diskFull", "Not enough disk space to prepare this file."],
    ["notStarted", "Couldn't start preparing this file."],
    ["tooLong", "This file is longer than Cuebo can play"],
  ] as const) {
    act(() => backend.audio.setStatus({ aux: [{ state: "failed", reason }, { state: "empty" }] }));
    expect(await slot(1).findByText(text)).toBeTruthy();
  }
});
