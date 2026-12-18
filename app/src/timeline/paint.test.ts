import { expect, test } from "vitest";
import type { Cue } from "../backend/port";
import type { Marker } from "./cueGeometry";
import { type PinScene, paintPins } from "./paint";

interface Call {
  name: string;
  args: unknown[];
  fill: unknown;
  alpha: number;
}

function recorder() {
  const calls: Call[] = [];
  const state: Record<string, unknown> = { fillStyle: "", globalAlpha: 1 };
  const context = new Proxy(state, {
    get(target, key: string) {
      if (key in target) return target[key];
      return (...args: unknown[]) =>
        calls.push({
          name: key,
          args,
          fill: target.fillStyle,
          alpha: target.globalAlpha as number,
        });
    },
    set(target, key: string, value) {
      target[key] = value;
      return true;
    },
  }) as unknown as CanvasRenderingContext2D;
  return { context, calls };
}

function pin(id: string, x: number, extra: Partial<Marker> = {}): Marker {
  return {
    cue: { id } as Cue,
    x,
    fadeWidthPx: 0,
    color: `#${id}`,
    selected: false,
    locked: false,
    ...extra,
  };
}

const theme = { text: "#f2f0ec" };
const scene = (extra: Partial<PinScene>): PinScene => ({
  height: 120,
  pixelRatio: 1,
  pins: [],
  links: [],
  ...extra,
});
const rects = (calls: Call[]) => calls.filter((call) => call.name === "fillRect");

test("links lie under the pins, 2 px high and 6 px down, at 0.6 opacity", () => {
  const { context, calls } = recorder();
  paintPins(
    context,
    scene({ pins: [pin("aaa", 40)], links: [{ left: 10, width: 30, color: "#bbb" }] }),
    theme,
  );
  expect(calls[0]).toMatchObject({ name: "fillRect", args: [10, 6, 30, 2], fill: "#bbb" });
  expect(calls[0]?.alpha).toBe(0.6);
});

test("a pin is a line the whole height, 1 px at 0.85 or 2 px when selected, under a head", () => {
  const { context, calls } = recorder();
  paintPins(context, scene({ pins: [pin("aaa", 40), pin("ccc", 80, { selected: true })] }), theme);
  expect(rects(calls)).toEqual([
    { name: "fillRect", args: [40, 0, 1, 120], fill: "#aaa", alpha: 0.85 },
    { name: "fillRect", args: [80, 0, 2, 120], fill: "#ccc", alpha: 1 },
    { name: "fillRect", args: [77, 2, 7, 10], fill: "#ccc", alpha: 1 },
  ]);
  const heads = calls.filter((call) => call.name === "fill");
  expect(heads.map((call) => call.fill)).toEqual(["#aaa", theme.text]);
});

test("a selected pin is drawn over the pins it overlaps", () => {
  const { context, calls } = recorder();
  paintPins(
    context,
    scene({ pins: [pin("aaa", 40, { selected: true }), pin("bbb", 43), pin("ccc", 46)] }),
    theme,
  );
  expect(rects(calls).map((call) => call.fill)).toEqual(["#bbb", "#ccc", "#aaa", "#aaa"]);
});

test("lines sit on device pixels", () => {
  const sharp = recorder();
  paintPins(sharp.context, scene({ pins: [pin("aaa", 10.3)], pixelRatio: 2 }), theme);
  expect(rects(sharp.calls)[0]?.args[0]).toBe(10.5);
  const plain = recorder();
  paintPins(plain.context, scene({ pins: [pin("aaa", 10.3)] }), theme);
  expect(rects(plain.calls)[0]?.args[0]).toBe(10);
});

test("a fade is a wedge at 0.25 from under the head to the bottom at its end", () => {
  const { context, calls } = recorder();
  paintPins(context, scene({ pins: [pin("aaa", 40, { fadeWidthPx: 25 })] }), theme);
  const path = calls.slice(0, calls.findIndex((call) => call.name === "fill") + 1);
  expect(path.map((call) => [call.name, ...call.args])).toEqual([
    ["beginPath"],
    ["moveTo", 40, 14],
    ["lineTo", 65, 120],
    ["lineTo", 40, 120],
    ["closePath"],
    ["fill"],
  ]);
  expect(path.at(-1)?.alpha).toBe(0.25);
});
