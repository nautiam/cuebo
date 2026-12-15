import type { MediaAnalysis } from "../backend/port";
import type { View } from "./geometry";

export interface PeakLevels {
  levels: { framesPerBucket: number; min: Float32Array; max: Float32Array }[];
}

const MERGE = 4;

export function buildLevels(analysis: MediaAnalysis): PeakLevels {
  const levels = [
    { framesPerBucket: analysis.framesPerBucket, min: analysis.min, max: analysis.max },
  ];
  for (let below = levels[0]; below && below.max.length > 1; below = levels.at(-1)) {
    const count = Math.ceil(below.max.length / MERGE);
    const min = new Float32Array(count);
    const max = new Float32Array(count);
    for (let i = 0; i < count; i++) {
      const from = i * MERGE;
      const to = Math.min(from + MERGE, below.max.length);
      let low = below.min[from] ?? 0;
      let high = below.max[from] ?? 0;
      for (let j = from + 1; j < to; j++) {
        low = Math.min(low, below.min[j] ?? 0);
        high = Math.max(high, below.max[j] ?? 0);
      }
      min[i] = low;
      max[i] = high;
    }
    levels.push({ framesPerBucket: below.framesPerBucket * MERGE, min, max });
  }
  return { levels };
}

/** The lowest and highest sample in [fromSample, toSample), to the precision of the finest buckets. */
export function columnPeak(
  { levels }: PeakLevels,
  fromSample: number,
  toSample: number,
): [min: number, max: number] {
  const finest = levels[0];
  if (!finest) return [0, 0];
  let bucket = Math.max(0, Math.floor(fromSample / finest.framesPerBucket));
  const end = Math.min(finest.max.length, Math.ceil(toSample / finest.framesPerBucket));
  if (bucket >= end) return [0, 0];

  let low = Number.POSITIVE_INFINITY;
  let high = Number.NEGATIVE_INFINITY;
  while (bucket < end) {
    // Take the coarsest bucket that starts here and still ends inside the range.
    let level = 0;
    let size = 1;
    while (
      level + 1 < levels.length &&
      bucket % (size * MERGE) === 0 &&
      bucket + size * MERGE <= end
    ) {
      level += 1;
      size *= MERGE;
    }
    const index = bucket / size;
    low = Math.min(low, levels[level]?.min[index] ?? 0);
    high = Math.max(high, levels[level]?.max[index] ?? 0);
    bucket += size;
  }
  return [low, high];
}

/**
 * Min and max for every device pixel column of a view, interleaved.
 * Columns sit on a fixed grid of samples so that scrolling moves them without changing them.
 */
export function peakColumns(levels: PeakLevels, view: View, pixelRatio: number): Float32Array {
  const count = Math.ceil(view.widthPx * pixelRatio);
  const span = view.samplesPerPixel / pixelRatio;
  const first = Math.floor(view.startSample / span);
  const columns = new Float32Array(count * 2);
  for (let i = 0; i < count; i++) {
    const from = Math.floor((first + i) * span);
    const to = Math.max(from + 1, Math.floor((first + i + 1) * span));
    const [min, max] = columnPeak(levels, from, to);
    columns[i * 2] = min;
    columns[i * 2 + 1] = max;
  }
  return columns;
}
