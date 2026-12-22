import type { Cue, ProjectDocument } from "../backend/port";
import { nominalFps } from "../timecode/timecode";
import { duplicateNumbers, trackConsoleCues } from "./consoleCueNumbers";
import { attr, labelFrames } from "./grandma3";

/** grandMA2 counts timecode in thirtieths of a second, whatever its frame format. */
export const MA2_TICKS = 30;

const HEADER = [
  '\uFEFF<?xml version="1.0" encoding="utf-8"?>',
  '<MA xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xmlns="http://schemas.malighting.de/grandma2/xml/MA" xsi:schemaLocation="http://schemas.malighting.de/grandma2/xml/MA http://schemas.malighting.de/grandma2/xml/3.9.63/MA.xsd" major_vers="3" minor_vers="9" stream_vers="63">',
];

const FORMATS: Record<number, string> = { 24: "24 FPS", 25: "25 FPS", 30: "30 FPS" };

/** Cue `2.5` as grandMA2 stores it: number 2, sub_number 500. */
function numberParts(number: string): [string, string] {
  const thousandths = Math.round(Number(number) * 1000);
  return [String(Math.floor(thousandths / 1000)), String(thousandths % 1000)];
}

// As onPC names them itself, from the sequence.
const cueName = (label: string, number: string) =>
  attr(`${label === "" ? "Cue" : label} ${number}`);

/**
 * The timecode XML for the track at `index` (sequence `index + 1` on executor 1.`index + 1`), and
 * the sequence it points into. Events point at a cue by its place in the sequence, so the sequence
 * must hold exactly the cue numbers exported, which the sequence file makes it do.
 */
export function grandma2Xml(
  doc: ProjectDocument,
  index: number,
  cues: readonly Cue[],
): { text: string; sequence: string; warnings: string[] } {
  const track = doc.tracks[index];
  if (!track) return { text: "", sequence: "", warnings: [] };
  const rate = track.frameRate;
  const fps = nominalFps(rate);
  const exported = new Set(cues.map((cue) => cue.id));
  const { cues: all, numbers } = trackConsoleCues(doc, track);
  const start = labelFrames(track.offsetFrames, rate);
  const day = 86_400 * fps;
  const ticks = (frames: number) => Math.round((frames / fps) * MA2_TICKS);
  const timed = all
    .filter(({ cue }) => exported.has(cue.id))
    .map(({ cue, position }) => ({
      cue,
      // "2.50" and "2.5" are one cue on the console, so one place in the sequence.
      number: String(Number(numbers.get(cue.id) ?? "")),
      at: ticks((labelFrames(position, rate) - start + day) % day),
    }))
    .sort((a, b) => a.at - b.at);
  const distinct = [...new Set(timed.map(({ number }) => number))].sort(
    (a, b) => Number(a) - Number(b),
  );
  const steps = new Map(distinct.map((number, i) => [number, i + 1]));
  const sequence = index + 1;
  const name = attr(track.name);
  // shortcut: no track length in the document, so the timecode ends 10 s after its last event
  const length = (timed.at(-1)?.at ?? 0) + 10 * MA2_TICKS;
  const events = timed.flatMap(({ cue, number, at }, i) => [
    `\t\t\t\t<Event index="${i}" time="${at}" command="Goto" pressed="true" step="${steps.get(number)}">`,
    `\t\t\t\t\t<Cue name="${cueName(cue.label, number)}">`,
    "\t\t\t\t\t\t<No>1</No>",
    `\t\t\t\t\t\t<No>${sequence}</No>`,
    `\t\t\t\t\t\t<No>${steps.get(number)}</No>`,
    "\t\t\t\t\t</Cue>",
    "\t\t\t\t</Event>",
  ]);
  const text = [
    ...HEADER,
    `\t<Timecode index="${index}" name="${name}" lenght="${length}" offset="${ticks(start)}" frame_format="${FORMATS[fps] ?? "30 FPS"}">`,
    '\t\t<Track index="0" active="true" expanded="true">',
    `\t\t\t<Object name="${name} 1.${sequence}">`,
    "\t\t\t\t<No>30</No>",
    "\t\t\t\t<No>1</No>",
    "\t\t\t\t<No>1</No>",
    `\t\t\t\t<No>${sequence}</No>`,
    "\t\t\t</Object>",
    '\t\t\t<SubTrack index="0">',
    ...events,
    "\t\t\t</SubTrack>",
    "\t\t</Track>",
    "\t</Timecode>",
    "</MA>",
  ].join("\n");
  const labels = new Map<string, string>();
  for (const { cue, number } of timed) if (!labels.has(number)) labels.set(number, cue.label);
  const sequenceText = [
    ...HEADER,
    `\t<Sequ index="${index}" name="${name}">`,
    '\t\t<Cue xsi:nil="true" />',
    ...distinct.flatMap((number, i) => {
      const [whole, sub] = numberParts(number);
      const label = labels.get(number) ?? "";
      return [
        `\t\t<Cue index="${i + 1}">`,
        `\t\t\t<Number number="${whole}" sub_number="${sub}" />`,
        label === ""
          ? '\t\t\t<CuePart index="0" />'
          : `\t\t\t<CuePart index="0" name="${attr(label)}" />`,
        "\t\t</Cue>",
      ];
    }),
    "\t</Sequ>",
    "</MA>",
  ].join("\n");
  return {
    text,
    sequence: sequenceText,
    warnings: duplicateNumbers(
      track.name,
      timed.map(({ number }) => number),
    ),
  };
}
