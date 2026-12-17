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

// The frames asked for and not cancelled, in order; `shift()` runs the next one.
let frames: FrameRequestCallback[] = [];
let pending = new Map<number, FrameRequestCallback>();
let nextId = 0;

beforeEach(() => {
  initI18n("en");
  pending = new Map();
  nextId = 0;
  const queue = {
    get length() {
      return pending.size;
    },
    shift() {
      const [first] = pending.entries();
      if (!first) return undefined;
      pending.delete(first[0]);
      return first[1];
    },
  };
  frames = queue as unknown as FrameRequestCallback[];
  vi.stubGlobal("requestAnimationFrame", (callback: FrameRequestCallback) => {
    nextId += 1;
    pending.set(nextId, callback);
    return nextId;
  });
  vi.stubGlobal("cancelAnimationFrame", (id: number) => {
    pending.delete(id);
  });
  vi.spyOn(HTMLMediaElement.prototype, "play").mockResolvedValue(undefined);
  vi.spyOn(HTMLMediaElement.prototype, "pause").mockImplementation(() => {});
  // jsdom loads nothing; the element is taken to have its frames.
  vi.spyOn(HTMLMediaElement.prototype, "readyState", "get").mockReturnValue(4);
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

// Runs `count` animation frames, `stepMs` apart on Date.now.
function runFrames(count: number, start: { ms: number }, stepMs = 1000 / 60) {
  for (let i = 0; i < count; i += 1) {
    start.ms += stepMs;
    const next = frames.shift();
    act(() => next?.(start.ms));
  }
}

test("after a playback error the loop stops, and a new address starts it again", () => {
  const clockAt = { ms: 1_000_000 };
  vi.spyOn(Date, "now").mockImplementation(() => clockAt.ms);
  const play = vi.mocked(HTMLMediaElement.prototype.play);
  const props = {
    name: "a.mp4",
    offsetSeconds: 0,
    trackSeconds: 60,
    clock: () => ({ ...playing, receivedAtMs: clockAt.ms }),
  };
  const { rerender } = render(<VideoPicture url="http://127.0.0.1:4000/t/x/aux1?v=1" {...props} />);
  runFrames(3, clockAt);
  expect(play).toHaveBeenCalled();
  fireEvent.error(element() as HTMLVideoElement);
  play.mockClear();
  runFrames(10, clockAt);
  expect(play).not.toHaveBeenCalled();
  expect(frames).toHaveLength(0);
  rerender(<VideoPicture url="http://127.0.0.1:4000/t/x/aux1?v=2" {...props} />);
  runFrames(3, clockAt);
  expect(play).toHaveBeenCalled();
});

test("while the music stands still the element is checked only now and then", () => {
  const clockAt = { ms: 1_000_000 };
  vi.spyOn(Date, "now").mockImplementation(() => clockAt.ms);
  const paused = vi.spyOn(HTMLMediaElement.prototype, "paused", "get").mockReturnValue(true);
  const still = { ...playing, status: "paused" as const, positionSamples: 480000 };
  const at = { input: still };
  render(
    <VideoPicture
      url="http://127.0.0.1:4000/t/x/aux1?v=1"
      name="a.mp4"
      offsetSeconds={0}
      trackSeconds={60}
      clock={() => ({ ...at.input, receivedAtMs: clockAt.ms })}
    />,
  );
  runFrames(2, clockAt);
  expect(element()?.currentTime).toBeCloseTo(10, 2);
  paused.mockClear();
  runFrames(60, clockAt);
  // About one check every 250 ms in a second of 60 frames.
  expect(paused.mock.calls.length).toBeLessThanOrEqual(5);
  // A seek while stopped is followed at the next frame.
  at.input = { ...still, positionSamples: 1_440_000 };
  runFrames(1, clockAt);
  expect(element()?.currentTime).toBeCloseTo(30, 2);
});

test("while the element is still seeking it is not moved again", () => {
  const clockAt = { ms: 1_000_000 };
  vi.spyOn(Date, "now").mockImplementation(() => clockAt.ms);
  const seeking = vi.spyOn(HTMLMediaElement.prototype, "seeking", "get").mockReturnValue(false);
  render(
    <VideoPicture
      url="http://127.0.0.1:4000/t/x/aux1?v=1"
      name="a.mp4"
      offsetSeconds={0}
      trackSeconds={60}
      clock={() => ({ ...playing, receivedAtMs: 1_000_000 })}
    />,
  );
  const video = element() as HTMLVideoElement;
  let time = 0;
  let seeks = 0;
  Object.defineProperty(video, "currentTime", {
    configurable: true,
    get: () => time,
    set: (value: number) => {
      seeks += 1;
      time = value;
      seeking.mockReturnValue(true);
    },
  });
  // Each frame the music runs 100 ms on, past any drift tolerated.
  runFrames(8, clockAt, 100);
  expect(seeks).toBe(1);
  seeking.mockReturnValue(false);
  runFrames(1, clockAt, 100);
  expect(seeks).toBe(2);
});

test("seeks are spaced out even when each one ends at once", () => {
  const clockAt = { ms: 1_000_000 };
  vi.spyOn(Date, "now").mockImplementation(() => clockAt.ms);
  render(
    <VideoPicture
      url="http://127.0.0.1:4000/t/x/aux1?v=1"
      name="a.mp4"
      offsetSeconds={0}
      trackSeconds={60}
      clock={() => ({ ...playing, receivedAtMs: 1_000_000 })}
    />,
  );
  const video = element() as HTMLVideoElement;
  let seeks = 0;
  let time = 0;
  Object.defineProperty(video, "currentTime", {
    configurable: true,
    get: () => time,
    set: (value: number) => {
      seeks += 1;
      time = value;
    },
  });
  // 60 frames of a second, the music 200 ms on at each: far more than ten seeks are asked for.
  for (let i = 0; i < 60; i += 1) {
    clockAt.ms += 1000 / 60;
    time -= 0.2;
    const next = frames.shift();
    act(() => next?.(clockAt.ms));
  }
  expect(seeks).toBeGreaterThan(1);
  expect(seeks).toBeLessThanOrEqual(10);
});

test("a step that throws is logged once and the loop goes on", () => {
  const error = vi.spyOn(console, "error").mockImplementation(() => {});
  const clockAt = { ms: 1_000_000 };
  vi.spyOn(Date, "now").mockImplementation(() => clockAt.ms);
  const at = { fail: true };
  render(
    <VideoPicture
      url="http://127.0.0.1:4000/t/x/aux1?v=1"
      name="a.mp4"
      offsetSeconds={0}
      trackSeconds={60}
      clock={() => {
        if (at.fail) throw new Error("no clock");
        return { ...playing, receivedAtMs: clockAt.ms };
      }}
    />,
  );
  runFrames(3, clockAt);
  expect(frames).toHaveLength(1);
  expect(error).toHaveBeenCalledTimes(1);
  at.fail = false;
  runFrames(1, clockAt);
  expect(element()?.currentTime).toBeCloseTo(10, 2);
});

test("a clock with no sample rate leaves the element where it is", () => {
  const clockAt = { ms: 1_000_000 };
  vi.spyOn(Date, "now").mockImplementation(() => clockAt.ms);
  const { container } = render(
    <VideoPicture
      url="http://127.0.0.1:4000/t/x/aux1?v=1"
      name="a.mp4"
      offsetSeconds={0}
      trackSeconds={60}
      clock={() => ({ ...playing, sampleRate: 0, receivedAtMs: clockAt.ms })}
    />,
  );
  runFrames(3, clockAt);
  expect(element()?.currentTime).toBe(0);
  expect(box(container).dataset.black).toBe("true");
  expect(frames).toHaveLength(1);
});
