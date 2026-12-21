import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { Track } from "../backend/port";
import { sampleProject } from "../test/app";
import { loopFor, setLoopPoint, useLoops } from "../transport/loop";
import type { View } from "./geometry";
import { LoopBand } from "./LoopBand";

const RATE = 48_000;
const extent = { firstSample: 0, lastSample: 60 * RATE };
// 0.02 s a pixel, 10 s a page.
const view = (startSeconds: number): View => ({
  startSample: startSeconds * RATE,
  samplesPerPixel: 960,
  widthPx: 500,
});
const BOX = 50;
const [one, two] = sampleProject(["/one.wav", "/two.wav"]).tracks as [Track, Track];

beforeEach(() => {
  useLoops.setState({ byTrack: {}, heard: null, chasing: false, engine: false });
  // The lane sits BOX px in, and the band where its style puts it inside the lane.
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (
    this: HTMLElement,
  ) {
    const inside = this.classList.contains("timeline-loop")
      ? Number.parseFloat(this.style.left)
      : 0;
    return new DOMRect(BOX + inside, 0, 500, 20);
  });
});
afterEach(() => vi.restoreAllMocks());

const band = (shown: View, track: Track) => (
  <div>
    <LoopBand view={shown} track={track} sampleRate={RATE} extent={extent} />
  </div>
);

function loop(track: Track, a: number, b: number) {
  act(() => {
    setLoopPoint(track.id, "a", a);
    setLoopPoint(track.id, "b", b);
  });
}

test("a page turned during a drag puts the edge under the pointer in the new view", () => {
  loop(one, 2, 30);
  const { rerender } = render(band(view(0), one));
  fireEvent.pointerDown(screen.getByTestId("loop-edge-a"), { button: 0, clientX: BOX + 100 });
  expect(loopFor(one.id).a).toBe(2);
  rerender(band(view(10), one));
  fireEvent.pointerMove(window, { clientX: BOX + 100 });
  fireEvent.pointerUp(window, { clientX: BOX + 100 });
  expect(loopFor(one.id)).toMatchObject({ a: 12, b: 30 });
});

test("a track changed during a drag ends it: neither track's loop moves", () => {
  loop(one, 2, 30);
  loop(two, 3, 31);
  const { rerender } = render(band(view(0), one));
  fireEvent.pointerDown(screen.getByTestId("loop-edge-a"), { button: 0, clientX: BOX + 100 });
  rerender(band(view(0), two));
  fireEvent.pointerMove(window, { clientX: BOX + 250 });
  fireEvent.pointerUp(window, { clientX: BOX + 250 });
  expect(loopFor(one.id)).toMatchObject({ a: 2, b: 30 });
  expect(loopFor(two.id)).toMatchObject({ a: 3, b: 31 });
});

test("an edge dragged on while the band is out of view lands under the pointer", () => {
  loop(one, 2, 4);
  const { rerender } = render(band(view(0), one));
  fireEvent.pointerDown(screen.getByTestId("loop-edge-b"), { button: 0, clientX: BOX + 200 });
  rerender(band(view(10), one));
  expect(screen.queryByTestId("timeline-loop")).toBeNull();
  fireEvent.pointerMove(window, { clientX: BOX + 300 });
  fireEvent.pointerUp(window, { clientX: BOX + 300 });
  expect(loopFor(one.id)).toMatchObject({ a: 2, b: 16 });
});

test("a loop from far left of a deep zoom stays within what a browser draws", () => {
  // Browsers clamp a CSS length near 33.5M px: one sample a pixel, 14 min into the track.
  const long = { firstSample: 0, lastSample: 900 * RATE };
  const deep = { startSample: 834 * RATE - 500, samplesPerPixel: 1, widthPx: 800 };
  loop(one, 1, 834);
  render(
    <div>
      <LoopBand view={deep} track={one} sampleRate={RATE} extent={long} />
    </div>,
  );
  const style = screen.getByTestId("timeline-loop").style;
  const left = Number.parseFloat(style.left);
  expect(left).toBeGreaterThan(-30_000_000);
  expect(left + Number.parseFloat(style.width)).toBeCloseTo(500, 6);
});

test("a band gone mid-drag writes nothing more", () => {
  loop(one, 2, 30);
  const { unmount } = render(band(view(0), one));
  fireEvent.pointerDown(screen.getByTestId("loop-edge-a"), { button: 0, clientX: BOX + 100 });
  unmount();
  fireEvent.pointerMove(window, { clientX: BOX + 250 });
  fireEvent.pointerUp(window, { clientX: BOX + 250 });
  expect(loopFor(one.id)).toMatchObject({ a: 2, b: 30 });
});
