import { expect, test, vi } from "vitest";
import { createMockTransport } from "./mock";
import type { LoadedTrack } from "./port";

function setup() {
  let clock = 1000;
  const transport = createMockTransport(() => clock);
  const advance = (ms: number) => {
    clock += ms;
    transport.tick();
  };
  return { transport, advance };
}

const plain: LoadedTrack = {
  id: "a",
  sampleRate: 48000,
  frames: 96000,
  preRollSamples: 0,
  mediaPath: "/music/a.wav",
  frameRate: "30",
  offsetFrames: 0,
  ltcChannels: [],
  mainGainDb: 0,
  aux: [null, null],
};
const withPreRoll: LoadedTrack = { ...plain, id: "b", preRollSamples: 48000 };

test("playing advances by elapsed time at the track's sample rate", () => {
  const { transport, advance } = setup();
  transport.load(plain);
  expect(transport.getState()).toEqual({
    status: "stopped",
    trackId: "a",
    positionSamples: 0,
    sampleRate: 48000,
    engine: "mock",
    driver: "app",
  });
  advance(500);
  expect(transport.getState().positionSamples).toBe(0);
  transport.play();
  advance(500);
  expect(transport.getState().positionSamples).toBe(24000);
  expect(transport.getState().status).toBe("playing");
  advance(250);
  expect(transport.getState().positionSamples).toBe(36000);
});

test("playback starts in the pre-roll and stops at the end of the track", () => {
  const { transport, advance } = setup();
  transport.load(withPreRoll);
  expect(transport.getState().positionSamples).toBe(-48000);
  transport.play();
  advance(1000);
  expect(transport.getState().positionSamples).toBe(0);
  advance(2500);
  expect(transport.getState()).toMatchObject({ status: "stopped", positionSamples: 96000 });
  advance(1000);
  expect(transport.getState().positionSamples).toBe(96000);
  // Play at the end starts over.
  transport.play();
  expect(transport.getState()).toMatchObject({ status: "playing", positionSamples: -48000 });
});

test("seek clamps to the pre-roll start and the end", () => {
  const { transport, advance } = setup();
  transport.load(withPreRoll);
  transport.seek(-1e9);
  expect(transport.getState().positionSamples).toBe(-48000);
  transport.seek(Number.POSITIVE_INFINITY);
  expect(transport.getState().positionSamples).toBe(96000);
  transport.seek(1234.6);
  expect(transport.getState().positionSamples).toBe(1235);
  transport.seek(Number.NaN);
  expect(transport.getState().positionSamples).toBe(1235);
  // A seek while playing carries on from the new place.
  transport.play();
  advance(100);
  transport.seek(48000);
  advance(500);
  expect(transport.getState()).toMatchObject({ status: "playing", positionSamples: 72000 });
});

test("loading another track resets to its pre-roll start, stopped", () => {
  const { transport, advance } = setup();
  transport.load(plain);
  transport.play();
  advance(500);
  transport.load({ ...plain, id: "c", sampleRate: 44100, frames: 1000, preRollSamples: 441 });
  expect(transport.getState()).toEqual({
    status: "stopped",
    trackId: "c",
    positionSamples: -441,
    sampleRate: 44100,
    engine: "mock",
    driver: "app",
  });
  advance(500);
  expect(transport.getState().positionSamples).toBe(-441);
  transport.load(null);
  expect(transport.getState()).toMatchObject({
    status: "stopped",
    trackId: null,
    positionSamples: 0,
  });
});

test("with return-to-start on, pause goes back to where play began", () => {
  const { transport, advance } = setup();
  transport.load(plain);
  transport.seek(10000);
  transport.play();
  advance(500);
  transport.pause();
  expect(transport.getState()).toMatchObject({ status: "paused", positionSamples: 34000 });

  transport.setReturnToStart(true);
  transport.seek(10000);
  transport.play();
  advance(500);
  transport.pause();
  expect(transport.getState()).toMatchObject({ status: "paused", positionSamples: 10000 });
  // Moving the playhead while it plays moves the place to return to.
  transport.play();
  advance(100);
  transport.seek(20000);
  advance(100);
  transport.pause();
  expect(transport.getState()).toMatchObject({ status: "paused", positionSamples: 20000 });
  // Running into the end is a stop too.
  transport.play();
  advance(5000);
  expect(transport.getState()).toMatchObject({ status: "stopped", positionSamples: 20000 });
});

test("play does nothing without a track or without audio", () => {
  const { transport, advance } = setup();
  transport.play();
  expect(transport.getState().status).toBe("stopped");
  transport.load({ ...plain, id: "empty", frames: 0, preRollSamples: 48000, mediaPath: null });
  transport.play();
  advance(500);
  expect(transport.getState()).toMatchObject({ status: "stopped", positionSamples: -48000 });
  transport.pause();
  expect(transport.getState().status).toBe("stopped");
});

test("listeners hear each change once and nothing after they leave", () => {
  const { transport, advance } = setup();
  const listener = vi.fn();
  const leave = transport.subscribe(listener);
  transport.load(plain);
  expect(listener).toHaveBeenCalledTimes(1);
  advance(500);
  transport.seek(0);
  expect(listener).toHaveBeenCalledTimes(1);
  transport.play();
  advance(10);
  expect(listener).toHaveBeenCalledTimes(3);
  expect(listener).toHaveBeenLastCalledWith(transport.getState());
  leave();
  advance(10);
  expect(listener).toHaveBeenCalledTimes(3);
});

// One second of audio after `plain`, with half a second of pre-roll.
const following: LoadedTrack = {
  ...plain,
  id: "next",
  sampleRate: 44100,
  frames: 44100,
  preRollSamples: 22050,
};

test("plays the next track at the end when told to", () => {
  const { transport, advance } = setup();
  transport.load(plain);
  transport.setNext(following, "playNext");
  transport.seek(90000);
  transport.play();
  advance(200);
  expect(transport.getState()).toMatchObject({
    status: "playing",
    trackId: "next",
    positionSamples: -22050,
    sampleRate: 44100,
  });
  advance(100);
  expect(transport.getState().positionSamples).toBe(-22050 + 4410);
  // The promise is used up: at the end of the next track it stops.
  advance(2000);
  expect(transport.getState()).toMatchObject({ status: "stopped", trackId: "next" });
});

test("plays the next track a load carries, and a load with none or a stop forgets it", () => {
  const { transport, advance } = setup();
  transport.load(plain, { next: following, endAction: "playNext" });
  transport.seek(90000);
  transport.play();
  advance(200);
  expect(transport.getState()).toMatchObject({ status: "playing", trackId: "next" });
  for (const promise of [undefined, { next: following, endAction: "stop" } as const]) {
    transport.load(plain, { next: following, endAction: "playNext" });
    transport.load(plain, promise);
    transport.seek(90000);
    transport.play();
    advance(200);
    expect(transport.getState()).toMatchObject({ status: "stopped", trackId: plain.id });
  }
});

test("goes to the next track and waits when told to", () => {
  const { transport, advance } = setup();
  transport.load(plain);
  transport.setReturnToStart(true);
  transport.setNext(following, "advance");
  transport.seek(90000);
  transport.play();
  advance(500);
  // Return to start does not apply to a move to the next track.
  expect(transport.getState()).toMatchObject({
    status: "stopped",
    trackId: "next",
    positionSamples: -22050,
  });
  transport.play();
  advance(100);
  expect(transport.getState().positionSamples).toBe(-22050 + 4410);
});

test("stops at the end by default", () => {
  const { transport, advance } = setup();
  transport.load(plain);
  transport.seek(90000);
  transport.play();
  advance(500);
  expect(transport.getState()).toMatchObject({
    status: "stopped",
    trackId: "a",
    positionSamples: 96000,
  });
  // A next track without "playNext" or "advance", or one with no audio, changes nothing.
  for (const [next, action] of [
    [following, "stop"],
    [{ ...following, frames: 0 }, "playNext"],
    [null, "advance"],
  ] as const) {
    transport.load(plain);
    transport.setNext(next, action);
    transport.seek(90000);
    transport.play();
    advance(500);
    expect(transport.getState()).toMatchObject({ status: "stopped", trackId: "a" });
  }
  // load forgets the promise.
  transport.load(plain);
  transport.setNext(following, "playNext");
  transport.load(plain);
  transport.seek(90000);
  transport.play();
  advance(500);
  expect(transport.getState().trackId).toBe("a");
});
