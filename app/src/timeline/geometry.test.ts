import { expect, test } from "vitest";
import {
  type Extent,
  fitAll,
  follow,
  sampleAtX,
  scrollBy,
  viewFromRange,
  xAtSample,
  zoomAt,
} from "./geometry";

// 5 s of pre-roll and 60 s of audio at 48 kHz.
const extent: Extent = { firstSample: -240000, lastSample: 2880000 };

test("zooming keeps the sample under the cursor still", () => {
  const view = fitAll(extent, 800);
  const under = sampleAtX(view, 300);
  const closer = zoomAt(view, 4, 300, extent);
  expect(closer.samplesPerPixel).toBeCloseTo(view.samplesPerPixel / 4, 9);
  expect(sampleAtX(closer, 300)).toBeCloseTo(under, 6);
  const back = zoomAt(closer, 0.5, 300, extent);
  expect(back.samplesPerPixel).toBeCloseTo(view.samplesPerPixel / 2, 9);
  expect(sampleAtX(back, 300)).toBeCloseTo(under, 6);
});

test("zoom stops at one sample per pixel and at the whole extent", () => {
  const view = fitAll(extent, 800);
  expect(zoomAt(view, 1e9, 400, extent).samplesPerPixel).toBe(1);
  const closer = zoomAt(view, 50, 700, extent);
  expect(zoomAt(closer, 1e-9, 700, extent)).toEqual(view);
});

test("scrolling cannot leave the extent", () => {
  const view = zoomAt(fitAll(extent, 800), 10, 400, extent);
  expect(scrollBy(view, -1e9, extent).startSample).toBe(extent.firstSample);
  const right = scrollBy(view, 1e9, extent);
  expect(sampleAtX(right, 800)).toBeCloseTo(extent.lastSample, 6);
  expect(scrollBy(view, 10, extent).startSample).toBeCloseTo(
    view.startSample + 10 * view.samplesPerPixel,
    6,
  );
  const whole = fitAll(extent, 800);
  expect(scrollBy(whole, 300, extent)).toEqual(whole);
});

test("fitAll shows the pre-roll and the last sample", () => {
  const view = fitAll(extent, 800);
  expect(view).toEqual({ startSample: -240000, samplesPerPixel: 3900, widthPx: 800 });
  expect(xAtSample(view, extent.lastSample)).toBe(800);
  expect(xAtSample(view, 0)).toBeCloseTo(240000 / 3900, 9);
  // A clip shorter than the window is not stretched beyond one sample per pixel.
  expect(fitAll({ firstSample: 0, lastSample: 100 }, 800).samplesPerPixel).toBe(1);
});

test("follow pages forward when the playhead passes the right edge and not before", () => {
  const view = zoomAt(fitAll(extent, 800), 10, 0, extent);
  const edge = sampleAtX(view, 800);
  expect(follow(view, edge - 1, extent)).toBe(view);
  expect(follow(view, edge, extent).startSample).toBe(edge);
  const last = follow(view, extent.lastSample - 10, extent);
  expect(sampleAtX(last, 800)).toBeCloseTo(extent.lastSample, 6);
  expect(follow(last, 0, extent).startSample).toBe(0);
});

test("a range becomes the view that shows exactly that range", () => {
  expect(viewFromRange(0, 480000, 800, extent)).toEqual({
    startSample: 0,
    samplesPerPixel: 600,
    widthPx: 800,
  });
  expect(viewFromRange(1000, 1100, 800, extent).samplesPerPixel).toBe(1);
  expect(viewFromRange(-1e9, 1e9, 800, extent)).toEqual(fitAll(extent, 800));
});
