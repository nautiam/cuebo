import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { expect, test } from "vitest";
import { MemoryBackend } from "../backend/memory";
import type { MediaAnalysis } from "../backend/port";
import { useDocument } from "../document/store";
import { useSettings } from "../settings/store";
import { installPageGuards } from "../shell/guards";
import { openApp, sampleProject } from "../test/app";
import { sampleAtFrame } from "../timecode/timecode";
import { createMockTransport } from "../transport/mock";
import type { Transport, TransportState } from "../transport/port";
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
