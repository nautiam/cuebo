import { act } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import {
  askBeforeOpenFile,
  askBeforeQuit,
  editsLocked,
  resetShowMode,
  setShowMode,
  useShowMode,
  watchPlayback,
} from "./showMode";

let playing = false;
const stopWatching = watchPlayback(() => playing);

afterEach(() => {
  playing = false;
  resetShowMode();
});

const answer = (ok: boolean) => act(() => useShowMode.getState().asking?.answer(ok));

test("starts off", () => {
  expect(useShowMode.getState().on).toBe(false);
  expect(editsLocked()).toBe(false);
});

test("turning on does not ask, and locks edits", async () => {
  playing = true;
  expect(await setShowMode(true)).toBe(true);
  expect(useShowMode.getState()).toMatchObject({ on: true, asking: null });
  expect(editsLocked()).toBe(true);
});

test("turning off while playing asks first and can be cancelled", async () => {
  await setShowMode(true);
  playing = true;
  const cancelled = setShowMode(false);
  expect(useShowMode.getState().asking?.kind).toBe("turnOff");
  answer(false);
  expect(await cancelled).toBe(false);
  expect(useShowMode.getState()).toMatchObject({ on: true, asking: null });

  const confirmed = setShowMode(false);
  answer(true);
  expect(await confirmed).toBe(true);
  expect(useShowMode.getState().on).toBe(false);
  expect(editsLocked()).toBe(false);
});

test("turning off while stopped does not ask", async () => {
  await setShowMode(true);
  expect(await setShowMode(false)).toBe(true);
  expect(useShowMode.getState()).toMatchObject({ on: false, asking: null });
});

test("quitting asks only in show mode and while playing", async () => {
  expect(await askBeforeQuit()).toBe(true);
  playing = true;
  expect(await askBeforeQuit()).toBe(true);
  await setShowMode(true);
  const quitting = askBeforeQuit();
  expect(useShowMode.getState().asking?.kind).toBe("quit");
  answer(false);
  expect(await quitting).toBe(false);
  const again = askBeforeQuit();
  answer(true);
  expect(await again).toBe(true);
  // Quitting does not turn show mode off by itself.
  expect(useShowMode.getState().on).toBe(true);
});

test("another kind of question while one is open is refused, not answered with it", async () => {
  await setShowMode(true);
  playing = true;
  const opening = askBeforeOpenFile();
  expect(await askBeforeQuit()).toBe(false);
  expect(useShowMode.getState().asking?.kind).toBe("openFile");
  answer(true);
  expect(await opening).toBe(true);
});

test("a second question while one is open shares its answer", async () => {
  await setShowMode(true);
  playing = true;
  const first = askBeforeQuit();
  const second = askBeforeQuit();
  answer(true);
  expect(await first).toBe(true);
  expect(await second).toBe(true);
  stopWatching();
  expect(await askBeforeQuit()).toBe(true);
});
