import { act, screen, waitFor, within } from "@testing-library/react";
import { expect, test } from "vitest";
import { openApp, sampleProject, startApp } from "../test/app";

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
