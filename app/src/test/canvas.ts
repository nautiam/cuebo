import { vi } from "vitest";

export interface CanvasCall {
  name: string;
  args: unknown[];
  fill: unknown;
  alpha: number;
}

/** A 2D context that keeps every call it gets, with the fill and alpha it was made with. */
export function recordingContext() {
  const calls: CanvasCall[] = [];
  const state: Record<string, unknown> = { fillStyle: "", globalAlpha: 1 };
  const context = new Proxy(state, {
    get(target, key: string) {
      if (key in target) return target[key];
      return (...args: unknown[]) => {
        calls.push({
          name: key,
          args,
          fill: target.fillStyle,
          alpha: target.globalAlpha as number,
        });
      };
    },
    set(target, key: string, value) {
      target[key] = value;
      return true;
    },
  }) as unknown as CanvasRenderingContext2D;
  return { context, calls };
}

/** Gives canvases matching `selector` a recording context; the others keep jsdom's none. */
export function recordCanvas(selector: string) {
  const { context, calls } = recordingContext();
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(function (
    this: HTMLCanvasElement,
  ) {
    return this.matches(selector) ? context : null;
  } as HTMLCanvasElement["getContext"]);
  return calls;
}

/** The x of each pin's line in the last drawing, from the calls of `paintPins`. */
export function pinLines(calls: readonly CanvasCall[]) {
  const last = calls.findLastIndex((call) => call.name === "clearRect");
  return calls
    .slice(last + 1)
    .filter((call) => call.name === "fillRect" && call.args[1] === 0)
    .map((call) => ({ x: call.args[0] as number, width: call.args[2] as number, fill: call.fill }));
}

/** The links of the last drawing: 2 px bars 6 px down. */
export function linkBars(calls: readonly CanvasCall[]) {
  const last = calls.findLastIndex((call) => call.name === "clearRect");
  return calls
    .slice(last + 1)
    .filter((call) => call.name === "fillRect" && call.args[1] === 6 && call.args[3] === 2)
    .map((call) => ({
      left: call.args[0] as number,
      width: call.args[2] as number,
      fill: call.fill,
    }));
}
