/** Which samples the timeline shows: x in CSS pixels, samples relative to the start of the audio. */
export interface View {
  startSample: number;
  samplesPerPixel: number;
  widthPx: number;
}

/** firstSample is negative when the track has a pre-roll. */
export interface Extent {
  firstSample: number;
  lastSample: number;
}

export const MIN_SAMPLES_PER_PIXEL = 1;

export function sampleAtX(view: View, x: number): number {
  return view.startSample + x * view.samplesPerPixel;
}

export function xAtSample(view: View, sample: number): number {
  return (sample - view.startSample) / view.samplesPerPixel;
}

/** As xAtSample, held a page from the view: a deep zoom passes the ~33.5M px a browser draws. */
export function xNearView(view: View, sample: number): number {
  return Math.min(2 * view.widthPx, Math.max(-view.widthPx, xAtSample(view, sample)));
}

function widestScale(extent: Extent, widthPx: number): number {
  const span = extent.lastSample - extent.firstSample;
  return Math.max(MIN_SAMPLES_PER_PIXEL, span / Math.max(widthPx, 1));
}

export function clampView(view: View, extent: Extent): View {
  const samplesPerPixel = Math.min(
    Math.max(view.samplesPerPixel, MIN_SAMPLES_PER_PIXEL),
    widestScale(extent, view.widthPx),
  );
  const lastStart = Math.max(
    extent.firstSample,
    extent.lastSample - view.widthPx * samplesPerPixel,
  );
  const startSample = Math.min(Math.max(view.startSample, extent.firstSample), lastStart);
  return { startSample, samplesPerPixel, widthPx: view.widthPx };
}

export function fitAll(extent: Extent, widthPx: number): View {
  return {
    startSample: extent.firstSample,
    samplesPerPixel: widestScale(extent, widthPx),
    widthPx,
  };
}

/** A factor above 1 zooms in. The sample under anchorX stays where it is unless an end is reached. */
export function zoomAt(view: View, factor: number, anchorX: number, extent: Extent): View {
  const anchor = sampleAtX(view, anchorX);
  const { samplesPerPixel } = clampView(
    { ...view, samplesPerPixel: view.samplesPerPixel / factor },
    extent,
  );
  return clampView(
    { startSample: anchor - anchorX * samplesPerPixel, samplesPerPixel, widthPx: view.widthPx },
    extent,
  );
}

export function scrollBy(view: View, deltaPx: number, extent: Extent): View {
  return clampView(
    { ...view, startSample: view.startSample + deltaPx * view.samplesPerPixel },
    extent,
  );
}

export function viewFromRange(
  startSample: number,
  endSample: number,
  widthPx: number,
  extent: Extent,
): View {
  const samplesPerPixel = (endSample - startSample) / Math.max(widthPx, 1);
  return clampView({ startSample, samplesPerPixel, widthPx }, extent);
}

export function isVisible(view: View, sample: number): boolean {
  return sample >= view.startSample && sample < sampleAtX(view, view.widthPx);
}

/** Turns the page when the playhead leaves the view; returns the same view when it has not. */
export function follow(view: View, positionSamples: number, extent: Extent): View {
  if (isVisible(view, positionSamples)) return view;
  const next = clampView({ ...view, startSample: positionSamples }, extent);
  return next.startSample === view.startSample ? view : next;
}
