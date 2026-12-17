import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { initI18n } from "../i18n";
import type { VideoClockInput } from "./clock";
import { VideoPicture } from "./VideoView";

const playing: VideoClockInput = {
  status: "playing",
  positionSamples: 480000,
  sampleRate: 48000,
  heardAtMs: null,
  receivedAtMs: 0,
};

let frames: FrameRequestCallback[] = [];

beforeEach(() => {
  initI18n("en");
  frames = [];
  vi.stubGlobal("requestAnimationFrame", (callback: FrameRequestCallback) => {
    frames.push(callback);
    return frames.length;
  });
  vi.stubGlobal("cancelAnimationFrame", () => {});
  vi.spyOn(HTMLMediaElement.prototype, "play").mockResolvedValue(undefined);
  vi.spyOn(HTMLMediaElement.prototype, "pause").mockImplementation(() => {});
});

afterEach(() => {
  vi.unstubAllGlobals();
});

const box = (container: HTMLElement) => container.querySelector(".video-view") as HTMLElement;
const element = () => screen.queryByTestId("video-view") as HTMLVideoElement | null;

test("draws with its props alone, no provider and no store", () => {
  render(
    <VideoPicture
      url="http://127.0.0.1:4000/t/x/aux1?v=1"
      name="a.mp4"
      offsetSeconds={0}
      trackSeconds={60}
      clock={() => playing}
    >
      <span>over the picture</span>
    </VideoPicture>,
  );
  expect(element()?.getAttribute("src")).toBe("http://127.0.0.1:4000/t/x/aux1?v=1");
  expect(element()?.muted).toBe(true);
  expect(screen.getByText("over the picture")).toBeTruthy();
});

test("with no address the picture is black and there is no element", () => {
  const { container } = render(
    <VideoPicture url={null} name="" offsetSeconds={0} trackSeconds={null} clock={() => playing} />,
  );
  expect(element()).toBeNull();
  expect(box(container).dataset.black).toBe("true");
  expect(screen.queryByRole("alert")).toBeNull();
});

test("a missing file says so, and no element is made", () => {
  render(
    <VideoPicture
      url="http://127.0.0.1:4000/t/x/aux1?v=1"
      name="gone.mp4"
      offsetSeconds={0}
      trackSeconds={60}
      clock={() => playing}
      missing
    />,
  );
  expect(element()).toBeNull();
  expect(screen.getByRole("alert").textContent).toBe("Video file not found: gone.mp4");
});

test("a file the element cannot play says so, and the overlay goes", () => {
  render(
    <VideoPicture
      url="http://127.0.0.1:4000/t/x/aux1?v=1"
      name="broken.mov"
      offsetSeconds={0}
      trackSeconds={60}
      clock={() => playing}
    >
      <span>note</span>
    </VideoPicture>,
  );
  fireEvent.error(element() as HTMLVideoElement);
  expect(screen.getByRole("alert").textContent).toBe("Cannot play this video: broken.mov");
  expect(screen.queryByText("note")).toBeNull();
});

test("a file the shell refused says it cannot play", () => {
  render(
    <VideoPicture
      url={null}
      name="bad.mp4"
      offsetSeconds={0}
      trackSeconds={60}
      clock={() => playing}
      refused
    />,
  );
  expect(screen.getByRole("alert").textContent).toBe("Cannot play this video: bad.mp4");
});

test("each frame follows the clock it is given, with the offset", () => {
  const { container } = render(
    <VideoPicture
      url="http://127.0.0.1:4000/t/x/aux1?v=1"
      name="a.mp4"
      offsetSeconds={2}
      trackSeconds={60}
      clock={() => ({ ...playing, receivedAtMs: Date.now() })}
    />,
  );
  act(() => frames.shift()?.(0));
  expect(element()?.currentTime).toBeCloseTo(8, 2);
  expect(box(container).dataset.black).toBeUndefined();
});
