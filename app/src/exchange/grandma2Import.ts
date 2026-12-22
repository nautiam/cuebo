import { MA2_TICKS } from "./grandma2";
import type { Ma3Track } from "./grandma3Import";

export interface Ma2Track extends Ma3Track {
  /** Events whose cue number was not known, so their place in the sequence stands for it. */
  byIndex: number;
  /** Events whose cue number came from the sequence file. */
  fromSequence: number;
}

export interface Ma2File {
  tracks: Ma2Track[];
}

export interface Ma2SequenceCue {
  number: string;
  label: string;
}

/** By sequence number, the cues of each sequence by their place in it. */
export type Ma2Sequences = Map<number, Map<number, Ma2SequenceCue>>;

// onPC names the cue of an event "<cue name> <cue number>", and "Cue <number>" when it has no name.
const NAMED = /^(?:(.*) )?(\d+(?:\.\d+)?)$/;
const WHOLE = /^\d+$/;
const ownLabel = (label = "") => (label === "Cue" ? "" : label);

const children = (parent: Element, name: string) =>
  Array.from(parent.children).filter((child) => child.nodeName === name);

function root(text: string): Element | null {
  const doc = new DOMParser().parseFromString(text.replace(/^\uFEFF/, ""), "application/xml");
  const element = doc.documentElement;
  if (doc.getElementsByTagName("parsererror").length > 0 || element.nodeName !== "MA") return null;
  return element;
}

const whole = (text: string | null) =>
  text !== null && WHOLE.test(text.trim()) ? Number(text) : null;

export function readGrandma2Sequence(text: string): Ma2Sequences | null {
  const element = root(text);
  const sequences = element ? children(element, "Sequ") : [];
  if (sequences.length === 0) return null;
  const read: Ma2Sequences = new Map();
  for (const sequence of sequences) {
    const cues = new Map<number, Ma2SequenceCue>();
    for (const cue of children(sequence, "Cue")) {
      const index = whole(cue.getAttribute("index"));
      const number = children(cue, "Number")[0];
      const main = whole(number?.getAttribute("number") ?? null);
      const sub = whole(number?.getAttribute("sub_number") ?? "0");
      if (index === null || main === null || sub === null) continue;
      cues.set(index, {
        number: String((main * 1000 + sub) / 1000),
        label: children(cue, "CuePart")[0]?.getAttribute("name") ?? "",
      });
    }
    read.set((whole(sequence.getAttribute("index")) ?? 0) + 1, cues);
  }
  return read;
}

function readTrack(
  element: Element,
  name: string,
  position: number,
  offset: number | null,
  sequences: Ma2Sequences | undefined,
): Ma2Track {
  // A file of one sequence was exported for this track, whatever number the sequence has now.
  const only = sequences?.size === 1 ? [...sequences.values()][0] : undefined;
  const track: Ma2Track = {
    name,
    position,
    offset: (offset ?? 0) / MA2_TICKS,
    events: [],
    goPlus: 0,
    byIndex: 0,
    fromSequence: 0,
    skipped: { otherToken: 0, noDestination: 0, unreadable: 0 },
  };
  for (const sub of children(element, "SubTrack")) {
    for (const event of children(sub, "Event")) {
      if (event.getAttribute("command") !== "Goto") {
        track.skipped.otherToken += 1;
        continue;
      }
      const cue = children(event, "Cue")[0];
      if (!cue) {
        track.skipped.noDestination += 1;
        continue;
      }
      const time = whole(event.getAttribute("time"));
      const [, sequence, place] = children(cue, "No").map((no) => whole(no.textContent));
      const index = place ?? whole(event.getAttribute("step"));
      const cueName = cue.getAttribute("name") ?? "";
      const named = NAMED.exec(cueName);
      // A name with the number says it all; without one the sequence and place are needed.
      if (offset === null || time === null || (!named && (!sequence || !index))) {
        track.skipped.unreadable += 1;
        continue;
      }
      const listed =
        named || !sequence || !index ? undefined : (only ?? sequences?.get(sequence))?.get(index);
      if (listed) track.fromSequence += 1;
      else if (!named) track.byIndex += 1;
      track.events.push({
        seconds: time / MA2_TICKS,
        number: named ? String(Number(named[2])) : (listed?.number ?? String(index)),
        label: named ? ownLabel(named[1]) : (listed?.label ?? cueName),
      });
    }
  }
  return track;
}

/**
 * The tracks with at least one cue to import; null when the text is not a grandMA2 timecode.
 * `sequencesFor` gives the sequence file chosen for the track at a position, if any.
 */
export function readGrandma2(
  text: string,
  sequencesFor?: (position: number) => Ma2Sequences | undefined,
): Ma2File | null {
  const element = root(text);
  const timecodes = element ? children(element, "Timecode") : [];
  if (timecodes.length === 0) return null;
  const tracks: Ma2Track[] = [];
  let position = 0;
  for (const timecode of timecodes) {
    const offset = whole(timecode.getAttribute("offset") ?? "0");
    const show = timecode.getAttribute("name") ?? "";
    for (const element of children(timecode, "Track")) {
      position += 1;
      const object = children(element, "Object")[0]?.getAttribute("name") ?? "";
      const name = [show, object].filter((part) => part !== "").join(": ");
      const track = readTrack(element, name, position, offset, sequencesFor?.(position));
      if (track.events.length > 0) tracks.push(track);
    }
  }
  return { tracks };
}
