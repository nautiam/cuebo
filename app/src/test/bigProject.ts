import type { MemoryBackend } from "../backend/memory";
import type { Cue, MediaAnalysis, ProjectDocument } from "../backend/port";
import { addCueType } from "../document/cueTypes";
import { newProject } from "../document/defaults";
import { addTrack } from "../document/tracks";

export const BIG_PROJECT_PATH = "/perf/big.cuebo";
const RATE = 48000;
const BUCKET = 256;

export interface BigProjectShape {
  tracks: number;
  bigCues: number;
  bigSeconds: number;
  otherCues: [number, number];
  otherSeconds: number;
  cueTypes: number;
}

export const BIG_SHAPE: BigProjectShape = {
  tracks: 40,
  bigCues: 3000,
  bigSeconds: 600,
  otherCues: [200, 500],
  otherSeconds: 240,
  cueTypes: 16,
};

// Seeded, so every run measures the same project.
function random(seed: number) {
  let state = seed >>> 0;
  return () => {
    state = (state * 1664525 + 1013904223) >>> 0;
    return state / 2 ** 32;
  };
}

const path = (index: number) => `/perf/song${String(index + 1).padStart(2, "0")}.wav`;
const seconds = (shape: BigProjectShape, index: number) =>
  index === 0 ? shape.bigSeconds : shape.otherSeconds;

export function bigProject(shape: BigProjectShape = BIG_SHAPE): ProjectDocument {
  let n = 0;
  const newId = () => `p${++n}`;
  let doc = newProject(newId);
  for (let type = doc.cueTypes.length; type < shape.cueTypes; type += 1) {
    doc = addCueType(doc, `Type ${type + 1}`, newId);
  }
  for (let index = 0; index < shape.tracks; index += 1) {
    doc = addTrack(doc, { mediaPath: path(index), frameRate: "30", preRollSeconds: 0 }, newId);
  }
  const next = random(7);
  const cues: Cue[] = [];
  doc.tracks.forEach((track, index) => {
    const [low, high] = shape.otherCues;
    const count = index === 0 ? shape.bigCues : low + Math.floor(next() * (high - low + 1));
    const frames = seconds(shape, index) * 30;
    for (let at = 0; at < count; at += 1) {
      const type = doc.cueTypes[Math.floor(next() * doc.cueTypes.length)];
      cues.push({
        id: `c${track.id}-${at}`,
        trackId: track.id,
        frame: Math.floor(next() * frames),
        typeId: type?.id ?? "",
        label: `Cue ${at + 1}`,
        number: next() < 0.5 ? String(at + 1) : null,
        fadeUp: next() < 0.3 ? 2 : null,
        fadeDown: null,
        fadeToNext: false,
        note: next() < 0.2 ? "Check with stage manager" : "",
        trigger: null,
        osc: "",
        command: "",
      });
    }
  });
  return { ...doc, cues };
}

function analysis(seconds: number, seed: number): MediaAnalysis {
  const buckets = Math.ceil((RATE * seconds) / BUCKET);
  const min = new Float32Array(buckets);
  const max = new Float32Array(buckets);
  const next = random(seed);
  for (let at = 0; at < buckets; at += 1) {
    const level = 0.2 + 0.6 * Math.abs(Math.sin(at / 900)) * next();
    max[at] = level;
    min[at] = -level;
  }
  return {
    sampleRate: RATE,
    channels: 2,
    frames: RATE * seconds,
    framesPerBucket: BUCKET,
    min,
    max,
    ltcHint: null,
  };
}

/** Puts the big project and its audio into `backend`, then queues it for Open…. */
export function seedBigProject(backend: MemoryBackend, shape: BigProjectShape = BIG_SHAPE) {
  const doc = bigProject(shape);
  doc.tracks.forEach((_, index) => {
    backend.seedMedia(path(index), analysis(seconds(shape, index), index + 1));
  });
  backend.seedProject(BIG_PROJECT_PATH, doc);
  backend.queuePick(BIG_PROJECT_PATH);
  return doc;
}
