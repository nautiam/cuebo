import { act, screen, waitFor, within } from "@testing-library/react";
import { expect, test } from "vitest";
import { MemoryBackend } from "../backend/memory";
import { updateSection } from "../settings/store";
import { openApp, sampleProject, startApp } from "../test/app";
import { cueOf, songProject } from "../test/cues";
import { createMockTransport } from "../transport/mock";

const clock = () => within(screen.getByRole("timer", { name: "Timecode" }));

test("the clock shows the offset timecode at the playhead and wraps at midnight", async () => {
  const doc = sampleProject(["/music/song.wav"]);
  const [track] = doc.tracks;
  // 23:59:59:00 at 30 fps.
  if (track) track.offsetFrames = 86399 * 30;
  const { services } = await openApp(doc);
  await waitFor(() => expect(services.transport.getState().trackId).toBe(track?.id));
  expect(clock().getByText("23:59:59:00")).toBeTruthy();
  expect(clock().getByText("30 FPS")).toBeTruthy();

  act(() => services.transport.seek(1600 * 29 + 800));
  expect(clock().getByText("23:59:59:29")).toBeTruthy();
  act(() => services.transport.seek(48000));
  expect(clock().getByText("00:00:00:00")).toBeTruthy();
});

test("the clock counts down to the offset through the pre-roll, and marks drop-frame", async () => {
  const doc = sampleProject(["/music/song.wav"]);
  const [track] = doc.tracks;
  if (track) Object.assign(track, { frameRate: "29.97", offsetFrames: 107892, preRollSeconds: 5 });
  const { services } = await openApp(doc);
  await waitFor(() => expect(services.transport.getState().positionSamples).toBe(-240000));
  // 5 s is 149.85 frames at 29.97: the pre-roll starts inside the frame 150 before the offset.
  expect(clock().getByText("00:59:55:00")).toBeTruthy();
  expect(clock().getByText("29.97 DF")).toBeTruthy();
  act(() => services.transport.seek(0));
  expect(clock().getByText("01:00:00:00")).toBeTruthy();
});

test("the clock shows dashes without a track", async () => {
  const { user } = await startApp();
  await user.click(screen.getByRole("button", { name: "New Project" }));
  expect(clock().getByText("--:--:--:--")).toBeTruthy();
});

async function clockWithCues(frames: number[]) {
  const base = songProject();
  const doc = { ...base, cues: frames.map((frame, index) => cueOf(base, `c${index}`, frame)) };
  const transport = createMockTransport(() => 0);
  await openApp(doc, new MemoryBackend(), transport);
  await waitFor(() => expect(transport.getState().sampleRate).toBe(48000));
  return transport;
}

test("shows the time to the next cue and since the previous one", async () => {
  const transport = await clockWithCues([30, 150]);
  act(() => transport.seek(187200));
  expect(clock().getByText("1.1s")).toBeTruthy();
  expect(clock().getByText("-2.9s")).toBeTruthy();
});

test("the previous cue reads 0.0s, not -0.0s, on the cue and just after it", async () => {
  const transport = await clockWithCues([30, 150]);
  act(() => transport.seek(48000));
  expect(clock().getByLabelText("Since the previous cue").textContent).toBe("0.0s");
  act(() => transport.seek(48000 + 2400));
  expect(clock().getByLabelText("Since the previous cue").textContent).toBe("0.0s");
  act(() => transport.seek(48000 + 9600));
  expect(clock().getByLabelText("Since the previous cue").textContent).toBe("-0.2s");
});

test("shows a dash where there is no next or previous cue", async () => {
  const transport = await clockWithCues([150]);
  act(() => transport.seek(0));
  expect(clock().getByLabelText("Since the previous cue").textContent).toBe("–");
  expect(clock().getByLabelText("To the next cue").textContent).toBe("5.0s");
  act(() => transport.seek(48000 * 10));
  expect(clock().getByLabelText("To the next cue").textContent).toBe("–");
});

test("shows no countdown when the setting is off", async () => {
  const transport = await clockWithCues([150]);
  await act(() => updateSection("cues", { countdown: false }));
  act(() => transport.seek(0));
  expect(clock().queryByLabelText("To the next cue")).toBeNull();
});
