import type { Cue, EosMessage, ProjectDocument } from "../backend/port";
import { formatTimecode, timecodeFromFrameNumber } from "../timecode/timecode";
import { cutUtf8 } from "./chamsys";
import { duplicateNumbers, trackConsoleCues } from "./consoleCueNumbers";

// cuebo_osc refuses a longer string argument, or one holding a zero byte.
const MAX_TEXT_BYTES = 256;

const clean = (text: string) =>
  // biome-ignore lint/suspicious/noControlCharactersInRegex: control characters are what it removes.
  cutUtf8(text.replace(/\r\n|[\u0000-\u001f\u007f]/g, " "), MAX_TEXT_BYTES);
const cmd = (text: string): EosMessage => ({ address: "/eos/newcmd", text });

/**
 * The OSC that sets up, on a running Eos, one event list per track that has cues (list n for
 * track n), each event firing its cue in cue list n at the cue's time. Cue contents are never
 * recorded. Eos has no 29.97 drop-frame list, so such a track goes out at 30 with a warning.
 */
export function eosMessages(
  doc: ProjectDocument,
  cues: readonly Cue[],
): { messages: EosMessage[]; warnings: string[] } {
  const sent = new Set(cues.map((cue) => cue.id));
  const messages: EosMessage[] = [];
  const warnings: string[] = [];
  doc.tracks.forEach((track, index) => {
    const rate = track.frameRate;
    const { cues: all, numbers } = trackConsoleCues(doc, track);
    const timed = all.filter(({ cue }) => sent.has(cue.id));
    if (timed.length === 0) return;
    if (rate === "29.97") warnings.push(`drop-frame:${track.name}`);
    const list = index + 1;
    // Eos re-sorts and renumbers events by time, so an old list is dropped, not written over.
    messages.push(
      cmd(`Delete Event ${list} / # #`),
      cmd(`Event ${list} / #`),
      cmd(`Event ${list} / SMPTE_Timecode #`),
      // A recreated list starts from defaults; a bare Internal or External would toggle.
      cmd(`Event ${list} / Source 1 #`),
      cmd(`Event ${list} / External Enable #`),
      cmd(`Event ${list} / Frame_Rate ${rate === "29.97" ? "30" : rate} #`),
      { address: `/eos/set/eventlist/${list}/label`, text: clean(track.name) },
      cmd(`Cue ${list} / Execute Timecode ${list} #`),
    );
    warnings.push(
      ...duplicateNumbers(
        track.name,
        timed.map(({ cue }) => numbers.get(cue.id) ?? ""),
      ),
    );
    timed.forEach(({ cue, position }, i) => {
      const number = numbers.get(cue.id) ?? "";
      const time = formatTimecode(timecodeFromFrameNumber(position, rate));
      const label = cue.label.trim() !== "" ? cue.label : cue.number || number;
      messages.push(cmd(`Event ${list} / ${i + 1} Cue ${list} / ${number} Time ${time} #`), {
        address: `/eos/set/event/${list}/${i + 1}/label`,
        text: clean(label),
      });
    });
  });
  return { messages, warnings };
}
