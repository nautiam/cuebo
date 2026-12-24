import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { createElement, Profiler, type ReactNode } from "react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { MemoryAudio, MemoryBackend } from "../backend/memory";
import type { ChannelSource, SlotLevels } from "../backend/port";
import { boot, ServicesProvider } from "../services";
import { FALL_DB_PER_SECOND, HOLD_MS, METER_FLOOR_DB, toDb } from "./levels";
import { MeterStrip } from "./MeterStrip";

class MeterBackend extends MemoryBackend {
  readonly engine = new MemoryAudio();
  override readonly audio = this.engine;
}

// Frames run when the test says, at the time it says.
let pending = new Map<number, FrameRequestCallback>();
let nextId = 0;
function frame(now: number): void {
  const due = [...pending.values()];
  pending = new Map();
  act(() => {
    for (const callback of due) callback(now);
  });
}

beforeEach(() => {
  pending = new Map();
  vi.stubGlobal("requestAnimationFrame", (callback: FrameRequestCallback) => {
    nextId += 1;
    pending.set(nextId, callback);
    return nextId;
  });
  vi.stubGlobal("cancelAnimationFrame", (id: number) => pending.delete(id));
});

afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  Reflect.deleteProperty(document, "hidden");
});

async function setup() {
  const backend = new MeterBackend();
  const services = await boot(backend, "en");
  const wrapper = ({ children }: { children: ReactNode }) =>
    createElement(ServicesProvider, { value: services }, children);
  const show = (
    routing: ChannelSource[] = ["left", "right"],
    slot: 1 | 2 | 3 = 1,
    compact = false,
  ) => render(<MeterStrip slot={slot} routing={routing} compact={compact} />, { wrapper });
  const send = (slots: SlotLevels[]) => act(() => backend.engine.emitMeters(slots));
  return { engine: backend.engine, show, send, wrapper };
}

const columns = () => screen.getAllByRole("meter");
const clips = (strip: HTMLElement) => [...strip.querySelectorAll<HTMLElement>(".meter-clip")];

test("each channel is a meter from −60 to 0 dBFS that reads the peak in whole dB", async () => {
  const { show, send } = await setup();
  show();
  send([{ slot: 1, live: true, peaks: [0.5, 0] }]);
  frame(0);
  const [left, right] = columns();
  expect(left?.getAttribute("aria-valuemin")).toBe("-60");
  expect(left?.getAttribute("aria-valuemax")).toBe("0");
  expect(left?.getAttribute("aria-valuenow")).toBe("-6");
  expect(right?.getAttribute("aria-valuenow")).toBe("-60");
  expect(left?.getAttribute("aria-label")).toBe("Channel 1, Left");
});

test("the mark holds the peak 1.5 s, then falls 20 dB a second", async () => {
  const { show, send } = await setup();
  const { container } = show(["left"]);
  send([{ slot: 1, live: true, peaks: [1] }]);
  frame(0);
  const hold = container.querySelector<HTMLElement>(".meter-hold") as HTMLElement;
  const at = () => Number.parseFloat(hold.style.left);
  expect(at()).toBe(100);
  frame(1500);
  expect(at()).toBe(100);
  // Half a second of fall is 10 dB: −10 dB is 5/6 of the scale.
  frame(2000);
  expect(at()).toBeCloseTo((50 / 60) * 100, 1);
});

test("a clip lights the channel's light red until it is clicked", async () => {
  const { show, send } = await setup();
  const { container } = show();
  send([{ slot: 1, live: true, peaks: [1, 0.5] }]);
  frame(0);
  const [first, second] = clips(container);
  expect(first?.dataset.clipped).toBe("true");
  expect(second?.dataset.clipped).toBe("false");
  frame(10_000);
  expect(first?.dataset.clipped).toBe("true");
  fireEvent.click(first as HTMLElement);
  expect(first?.dataset.clipped).toBe("false");
  expect(first?.getAttribute("aria-label")).toBe("Channel 1 clipped: click to clear");
});

test("with no device the strip is drawn faint and says so", async () => {
  const { show, send } = await setup();
  const { container } = show();
  const strip = within(container).getByTestId("meter-slot-1");
  // Nothing heard yet is no device too, and the routing gives the columns.
  expect(strip.dataset.live).toBe("false");
  expect(within(strip).getByText("No device")).toBeTruthy();
  expect(columns()).toHaveLength(2);
  send([{ slot: 1, live: true, peaks: [0.1, 0.1] }]);
  expect(strip.dataset.live).toBe("true");
  expect(within(strip).queryByText("No device")).toBeNull();
  send([{ slot: 1, live: false, peaks: [0.1, 0.1] }]);
  expect(within(strip).getByText("No device")).toBeTruthy();
});

test("the columns follow the number of channels the engine reports", async () => {
  const { show, send } = await setup();
  show();
  send([{ slot: 1, live: true, peaks: [0.5, 0.5] }]);
  expect(columns()).toHaveLength(2);
  send([{ slot: 1, live: true, peaks: [0.5, 0.5, 0.25, 0.25, 0, 0, 0, 0] }]);
  expect(columns()).toHaveLength(8);
  frame(0);
  expect(columns()[2]?.getAttribute("aria-valuenow")).toBe("-12");
  // Past the routing a channel is named by its number.
  expect(columns()[7]?.getAttribute("aria-label")).toBe("Channel 8, Channel 8");
});

test("the thin strip leaves out the channels that play nothing, and each bar keeps its channel", async () => {
  const { show, send } = await setup();
  const routing = Array.from({ length: 64 }, (): ChannelSource => "mute");
  routing[1] = "left";
  routing[62] = "ltc";
  const { container } = show(routing, 1, true);
  const names = () => columns().map((column) => column.getAttribute("aria-label"));
  expect(names()).toEqual(["Channel 2, Left", "Channel 63, LTC"]);
  const peaks = Array.from({ length: 66 }, () => 0);
  peaks[1] = 0.5;
  peaks[62] = 1;
  send([{ slot: 1, live: true, peaks }]);
  frame(0);
  // The two channels past the routing are never played.
  expect(names()).toEqual(["Channel 2, Left", "Channel 63, LTC"]);
  expect(columns().map((column) => column.getAttribute("aria-valuenow"))).toEqual(["-6", "0"]);
  expect(clips(container).map((clip) => clip.dataset.clipped)).toEqual(["false", "true"]);
  fireEvent.click(clips(container)[1] as HTMLElement);
  expect(clips(container)[1]?.dataset.clipped).toBe("false");
});

test("LTC turned off falls to the floor after the hold and the fall, and holds no old peak", async () => {
  const { show, send } = await setup();
  const { container } = show(["left", "ltc"]);
  send([{ slot: 1, live: true, peaks: [0.5, 0.25] }]);
  frame(0);
  // No report since: each frame is silence.
  const gone = HOLD_MS + ((toDb(0.25) - METER_FLOOR_DB) / FALL_DB_PER_SECOND) * 1000;
  frame(gone - 100);
  const ltcHold = container.querySelectorAll<HTMLElement>(".meter-hold")[1] as HTMLElement;
  expect(ltcHold.hidden).toBe(false);
  frame(gone + 1);
  expect(ltcHold.hidden).toBe(true);
  expect(columns()[1]?.getAttribute("aria-valuenow")).toBe("-60");
});

test("levels are asked for while a strip is shown, and not while none is or the window is hidden", async () => {
  const { engine, show } = await setup();
  // Each call waits for the shell to answer the one before it.
  const answered = () => act(async () => {});
  const one = show();
  const two = show(["ltc"], 2);
  expect(engine.meterWatches).toEqual([true]);
  one.unmount();
  await answered();
  expect(engine.meterWatches).toEqual([true]);
  let hidden = true;
  Object.defineProperty(document, "hidden", { configurable: true, get: () => hidden });
  act(() => document.dispatchEvent(new Event("visibilitychange")));
  await answered();
  expect(engine.meterWatches).toEqual([true, false]);
  hidden = false;
  act(() => document.dispatchEvent(new Event("visibilitychange")));
  await answered();
  expect(engine.meterWatches).toEqual([true, false, true]);
  two.unmount();
  await answered();
  expect(engine.meterWatches).toEqual([true, false, true, false]);
});

test("a strip's bars move without rendering it again", async () => {
  const { send, wrapper } = await setup();
  let renders = 0;
  render(
    <Profiler id="strip" onRender={() => (renders += 1)}>
      <MeterStrip slot={1} routing={["left", "right"]} />
    </Profiler>,
    { wrapper },
  );
  send([{ slot: 1, live: true, peaks: [0.5, 0.5] }]);
  frame(0);
  const column = columns()[0];
  const before = renders;
  for (let at = 1; at <= 10; at += 1) {
    send([{ slot: 1, live: true, peaks: [0.1 * at, 0.5] }]);
    frame(at * 33);
  }
  expect(renders).toBe(before);
  // The same element all along, updated in place.
  expect(columns()[0]).toBe(column);
  expect(column?.getAttribute("aria-valuenow")).toBe("0");
});

test("two reports between two frames both count: a clip in the first is not lost", async () => {
  const { show, send } = await setup();
  const { container } = show();
  send([{ slot: 1, live: true, peaks: [1, 0.1] }]);
  send([{ slot: 1, live: true, peaks: [0.1, 0.5] }]);
  frame(0);
  const [first, second] = clips(container);
  expect(first?.dataset.clipped).toBe("true");
  expect(second?.dataset.clipped).toBe("false");
  expect(columns()[0]?.getAttribute("aria-valuenow")).toBe("0");
  expect(columns()[1]?.getAttribute("aria-valuenow")).toBe("-6");
});

test("a strip shown after a report does not take that report as new", async () => {
  const { show, send } = await setup();
  const one = show();
  send([{ slot: 1, live: true, peaks: [1, 1] }]);
  frame(0);
  expect(clips(one.container)[0]?.dataset.clipped).toBe("true");
  const two = show();
  frame(33);
  expect(clips(two.container).map((clip) => clip.dataset.clipped)).toEqual(["false", "false"]);
  const fresh = within(two.container).getAllByRole("meter");
  expect(fresh.map((column) => column.getAttribute("aria-valuenow"))).toEqual(["-60", "-60"]);
});

test("a report that changes the number of channels is not read twice", async () => {
  const { show, send } = await setup();
  const { container } = show(["left"]);
  send([{ slot: 1, live: true, peaks: [1, 1] }]);
  frame(0);
  fireEvent.click(clips(container)[0] as HTMLElement);
  frame(33);
  expect(clips(container).map((clip) => clip.dataset.clipped)).toEqual(["false", "true"]);
});

test("the reading is never above 0 dB, however high the peak", async () => {
  const { show, send } = await setup();
  show();
  send([{ slot: 1, live: true, peaks: [1.5, Number.POSITIVE_INFINITY] }]);
  frame(0);
  expect(columns().map((column) => column.getAttribute("aria-valuenow"))).toEqual(["0", "0"]);
});

test("a request for levels waits for the one before it, so the shell hears them in order", async () => {
  const { engine, show } = await setup();
  const answers: (() => void)[] = [];
  const watch = vi
    .spyOn(engine, "watchMeters")
    .mockImplementation(() => new Promise<void>((resolve) => answers.push(resolve)));
  const strip = show();
  expect(watch.mock.calls).toEqual([[true]]);
  let hidden = true;
  Object.defineProperty(document, "hidden", { configurable: true, get: () => hidden });
  act(() => document.dispatchEvent(new Event("visibilitychange")));
  hidden = false;
  act(() => document.dispatchEvent(new Event("visibilitychange")));
  hidden = true;
  act(() => document.dispatchEvent(new Event("visibilitychange")));
  // Nothing more until the shell has answered the first.
  expect(watch.mock.calls).toEqual([[true]]);
  await act(async () => answers.shift()?.());
  // Then only where the page stands now: hidden, so off.
  expect(watch.mock.calls).toEqual([[true], [false]]);
  hidden = false;
  act(() => document.dispatchEvent(new Event("visibilitychange")));
  expect(watch.mock.calls).toEqual([[true], [false]]);
  await act(async () => answers.shift()?.());
  expect(watch.mock.calls).toEqual([[true], [false], [true]]);
  await act(async () => answers.shift()?.());
  strip.unmount();
  expect(watch.mock.calls).toEqual([[true], [false], [true], [false]]);
  await act(async () => answers.shift()?.());
});

test("a refused request for levels is asked again on the next change", async () => {
  const { engine, show } = await setup();
  vi.spyOn(console, "error").mockImplementation(() => {});
  const watch = vi.spyOn(engine, "watchMeters").mockRejectedValueOnce(new Error("busy"));
  show();
  await act(async () => {});
  act(() => document.dispatchEvent(new Event("visibilitychange")));
  expect(watch.mock.calls).toEqual([[true], [true]]);
});

test("a refused stop is sent again, so the shell does not go on sending", async () => {
  const { engine, show } = await setup();
  vi.spyOn(console, "error").mockImplementation(() => {});
  const watch = vi.spyOn(engine, "watchMeters");
  const one = show();
  const two = show(["ltc"], 2);
  watch.mockRejectedValueOnce(new Error("busy"));
  let hidden = true;
  Object.defineProperty(document, "hidden", { configurable: true, get: () => hidden });
  act(() => document.dispatchEvent(new Event("visibilitychange")));
  await act(async () => {});
  act(() => document.dispatchEvent(new Event("visibilitychange")));
  expect(watch.mock.calls).toEqual([[true], [false], [false]]);
  hidden = false;
  one.unmount();
  two.unmount();
});

test("a request refused every time is tried again a few times, spaced out, then left", async () => {
  // Frames stay the test's own: faked, ten minutes of them took seconds under load.
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  const { engine, show } = await setup();
  vi.spyOn(console, "error").mockImplementation(() => {});
  const watch = vi.spyOn(engine, "watchMeters").mockRejectedValue(new Error("busy"));
  show();
  await act(async () => {});
  expect(watch).toHaveBeenCalledTimes(1);
  await act(async () => {
    await vi.advanceTimersByTimeAsync(100);
  });
  expect(watch).toHaveBeenCalledTimes(1);
  for (let round = 0; round < 10; round += 1) {
    await act(async () => {
      await vi.advanceTimersByTimeAsync(60_000);
    });
  }
  const tries = watch.mock.calls.length;
  expect(tries).toBeGreaterThan(1);
  expect(tries).toBeLessThanOrEqual(6);
});
