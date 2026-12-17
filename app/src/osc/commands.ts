import { useEffect } from "react";
import type { OscCommand } from "../backend/port";
import { selectedTrackBounds } from "../cues/bounds";
import { trackCues } from "../document/cueQueries";
import { useDocument } from "../document/store";
import { trackLength } from "../project/mediaCache";
import { useSession } from "../project/session";
import { type Services, useServices } from "../services";
import { runAction, showNoteOverlay, switchLoop } from "../shortcuts/actions";
import { nearestFrameSample, sampleAtFrame } from "../timecode/timecode";
import { loopsLocked, setLoopRange } from "../transport/loop";
import { adjustVolumeFromOsc, setVolumeFromOsc } from "../transport/volume";

type Reach = Pick<Services, "transport" | "lifecycle" | "backend">;

const tell = (key: string, values: Record<string, unknown> = {}) =>
  useSession.setState({ notice: { kind: "info", key, values } });

const WHOLE = /^\d+$/;

function seekSeconds(seconds: number, { transport }: Reach): void {
  const bounds = selectedTrackBounds();
  if (!bounds || !Number.isFinite(seconds)) return;
  const { sampleRate } = transport.getState();
  transport.seek(
    nearestFrameSample(Math.round(seconds * sampleRate), sampleRate, bounds.track.frameRate),
  );
}

/** A cue of the selected track by its number, then by its label; 5.0 is the cue 5. */
function seekCue(text: string, { transport }: Reach): void {
  const wanted = text.trim();
  const { document, selectedTrackId, selectCues } = useDocument.getState();
  const track = document.tracks.find((candidate) => candidate.id === selectedTrackId);
  const cues = trackCues(document, selectedTrackId, null);
  const number = Number(wanted);
  const found =
    cues.find((cue) => cue.number !== null && cue.number === wanted) ??
    (wanted !== "" && Number.isFinite(number)
      ? cues.find((cue) => cue.number !== null && Number(cue.number) === number)
      : undefined) ??
    cues.find((cue) => cue.label.trim().toLowerCase() === wanted.toLowerCase() && wanted !== "");
  if (!found || !track) {
    tell("osc.cueNotFound", { cue: text });
    return;
  }
  transport.seek(sampleAtFrame(found.frame, transport.getState().sampleRate, track.frameRate));
  selectCues([found.id], found.id);
}

/** A track by its place, counted from 1, or by its name. */
function selectTrack(which: string | number): void {
  const { document, selectTrack: choose } = useDocument.getState();
  const text = String(which).trim();
  const place = typeof which === "number" ? which : WHOLE.test(text) ? Number(text) : Number.NaN;
  const named = () =>
    document.tracks.find((track) => track.name.trim().toLowerCase() === text.toLowerCase());
  const found = Number.isInteger(place) && place >= 1 ? document.tracks[place - 1] : undefined;
  const track = found ?? (typeof which === "string" ? named() : undefined);
  if (track) choose(track.id);
  else tell("osc.trackNotFound", { track: String(which) });
}

function saveProject({ lifecycle }: Reach): void {
  const saving = lifecycle.saveInPlace();
  if (saving === "noFile") tell("osc.saveNoFile");
  else if (saving === "busy") tell("osc.saveBusy");
}

/**
 * Runs a command that came in over OSC as the key for it would run. None of them changes the
 * project, so Show Mode lets them through, all but the loop.
 */
export function runOscCommand(command: OscCommand, reach: Reach): void {
  if (useSession.getState().screen !== "project") return;
  const { transport } = reach;
  switch (command.command) {
    case "play":
      transport.play();
      break;
    case "pause":
      transport.pause();
      break;
    case "stop":
      transport.pause();
      runAction("toTrackStart", reach);
      break;
    case "playPause":
      runAction("playPause", reach);
      break;
    case "goto":
      if (typeof command.seconds === "number") seekSeconds(command.seconds, reach);
      break;
    case "cueNext":
      runAction("nextCue", reach);
      break;
    case "cuePrev":
      runAction("previousCue", reach);
      break;
    case "cueGoto":
      if (typeof command.cue === "string") seekCue(command.cue, reach);
      break;
    case "trackSelect":
      if (command.track !== undefined) selectTrack(command.track);
      break;
    case "trackNext":
      runAction("nextTrack", reach);
      break;
    case "trackPrev":
      runAction("previousTrack", reach);
      break;
    case "stopChasing":
      transport.stopChasing();
      break;
    case "abloop":
      switchLoop(reach, command.on);
      break;
    case "volumeSet":
      if (typeof command.value === "number") setVolumeFromOsc(command.value, reach.backend);
      break;
    case "volumeAdjust":
      if (typeof command.value === "number") adjustVolumeFromOsc(command.value, reach.backend);
      break;
    case "labelShow":
      showNoteOverlay(true);
      break;
    case "labelHide":
      showNoteOverlay(false);
      break;
    case "projectSave":
      saveProject(reach);
      break;
    case "abloopSet": {
      const { trackId } = transport.getState();
      const { startSeconds: a, endSeconds: b } = command;
      if (!trackId || loopsLocked() || !Number.isFinite(a) || !Number.isFinite(b)) break;
      const length = trackLength(trackId);
      // Both points past the end would loop the last frame, which nobody asks for.
      if (length && Math.min(a as number, b as number) * length.sampleRate >= length.frames) break;
      setLoopRange(trackId, a as number, b as number);
      break;
    }
    default:
  }
}

/** Listens for the commands the shell hears on its OSC port. */
export function useOscCommands(): void {
  const services = useServices();
  const audio = services.backend.audio;
  useEffect(
    () => audio?.onOscCommand((command) => runOscCommand(command, services)),
    [audio, services],
  );
}
