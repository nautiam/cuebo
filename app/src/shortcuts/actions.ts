import type { BackendError, FrameRate } from "../backend/port";
import { selectedTrackBounds } from "../cues/bounds";
import { dropCue } from "../cues/drop";
import {
  activeCue,
  beginEdit,
  type CueCell,
  findCue,
  shownCues,
  useCueSession,
} from "../cues/session";
import { dropSlots, nextCueIndex, trackCues } from "../document/cueQueries";
import { editableCueIds, moveDelta } from "../document/cues";
import { useDocument } from "../document/store";
import { useUi } from "../panels/ui";
import { useSession } from "../project/session";
import type { Services } from "../services";
import { updateSection, updateSettings, useSettings } from "../settings/store";
import { editsLocked, setShowMode } from "../show/showMode";
import { frameAtSample, nominalFps, sampleAtFrame } from "../timecode/timecode";
import { toggleLineUp } from "../timeline/lineUp";
import { loopFor, loopsLocked, setLoopOn, setLoopPoint } from "../transport/loop";
import { toggleVideoWindow } from "../video/feed";
import { getVideoWindowControl } from "../video/windowBridge";
import type { Action, DropAction } from "./keymap";

type Reach = Pick<Services, "transport" | "lifecycle" | "backend">;
type Size = "small" | "medium" | "large";

function listed() {
  const { document, selectedTrackId } = useDocument.getState();
  return trackCues(document, selectedTrackId, useCueSession.getState().solo);
}

/** The playhead's frame on the selected track, negative in the pre-roll. */
function playhead({ transport }: Reach) {
  const bounds = selectedTrackBounds();
  if (!bounds) return null;
  const { positionSamples, sampleRate } = transport.getState();
  const rate = bounds.track.frameRate;
  const frame = frameAtSample(positionSamples, sampleRate, rate);
  const seekFrame = (to: number) => transport.seek(sampleAtFrame(to, sampleRate, rate));
  return { bounds, frame, seekFrame };
}

function stepFrames(size: Size, rate: FrameRate): number {
  const { amount, unit } = useSettings.getState().settings.shortcuts.nudge[size];
  return unit === "seconds" ? amount * nominalFps(rate) : amount;
}

// Steps are counted in frames, so the playhead always lands on a frame boundary.
function nudge(reach: Reach, direction: 1 | -1, size: Size): void {
  const at = playhead(reach);
  if (at) at.seekFrame(at.frame + direction * stepFrames(size, at.bounds.track.frameRate));
}

// The cues and the playhead move together, so the cue stays under the playhead it was put on.
function nudgeCues(reach: Reach, direction: 1 | -1, size: Size): void {
  const at = playhead(reach);
  if (!at) return;
  const store = useDocument.getState();
  const ids = editableCueIds(store.document, store.selectedCueIds);
  const chosen = new Set(ids);
  const moving = store.document.cues.filter((cue) => chosen.has(cue.id));
  const step = direction * stepFrames(size, at.bounds.track.frameRate);
  const delta = moving.length > 0 ? moveDelta(store.document, ids, step, at.bounds.maxFrame) : step;
  if (moving.length > 0) store.moveCues(ids, delta, at.bounds.maxFrame);
  at.seekFrame(at.frame + delta);
}

function goToNeighbourCue(reach: Reach, step: 1 | -1): void {
  const at = playhead(reach);
  if (!at) return;
  const cues = listed();
  const selected = useDocument.getState().selectedCueIds;
  // Several cues can share a frame: from the selected one, walk the list instead.
  const from = cues.findIndex((cue) => cue.id === selected[0] && cue.frame === at.frame);
  const index =
    selected.length === 1 && from >= 0
      ? from + step
      : step === 1
        ? nextCueIndex(cues, at.frame)
        : cues.filter((cue) => cue.frame < at.frame).length - 1;
  const cue = cues[index];
  if (!cue) return;
  at.seekFrame(cue.frame);
  useDocument.getState().selectCues([cue.id], cue.id);
}

function snapToPlayhead(reach: Reach): void {
  const at = playhead(reach);
  if (!at) return;
  const store = useDocument.getState();
  const ids = editableCueIds(store.document, store.selectedCueIds);
  const chosen = new Set(ids);
  let earliest = Number.POSITIVE_INFINITY;
  for (const cue of store.document.cues) {
    if (chosen.has(cue.id) && cue.frame < earliest) earliest = cue.frame;
  }
  if (earliest === Number.POSITIVE_INFINITY) return;
  const target = Math.max(0, Math.min(at.frame, at.bounds.maxFrame ?? Number.POSITIVE_INFINITY));
  store.moveCues(ids, target - earliest, at.bounds.maxFrame);
}

function editActive(reach: Reach, cell: CueCell): void {
  const at = playhead(reach);
  const cue = at ? activeCue(listed(), at.frame) : undefined;
  if (cue) beginEdit(cue.id, cell, reach);
}

function toggleCueSetting(key: "labelOnCreate" | "pauseWhileLabelling"): void {
  const on = !useSettings.getState().settings.cues[key];
  void updateSection("cues", { [key]: on });
  useSession.setState({
    notice: { kind: "info", key: `shortcuts.${key}.${on ? "on" : "off"}` },
  });
}

function selectNeighbour(step: 1 | -1): void {
  const { document, selectedTrackId, selectTrack } = useDocument.getState();
  const index = document.tracks.findIndex((track) => track.id === selectedTrackId);
  const neighbour = document.tracks[index + step];
  if (index >= 0 && neighbour) selectTrack(neighbour.id);
}

// On the loaded track, at the start of the playhead's frame; never in the pre-roll.
function markLoop({ transport }: Reach, which: "a" | "b"): void {
  const { trackId, positionSamples, sampleRate } = transport.getState();
  const track = useDocument.getState().document.tracks.find((one) => one.id === trackId);
  if (!trackId || !track || loopsLocked()) return;
  const frame = Math.max(0, frameAtSample(positionSamples, sampleRate, track.frameRate));
  setLoopPoint(trackId, which, sampleAtFrame(frame, sampleRate, track.frameRate) / sampleRate);
}

/** Turns the loaded track's loop on or off; `on` absent toggles it. */
export function switchLoop({ transport }: Reach, on?: boolean): void {
  const { trackId } = transport.getState();
  if (!trackId || loopsLocked()) return;
  setLoopOn(trackId, on ?? !loopFor(trackId).on);
}

function dropOnSlot(action: DropAction, reach: Reach): void {
  const slot = Number(action.slice("dropCue".length)) - 1;
  const { document, selectedTrackId } = useDocument.getState();
  const type = dropSlots(document, selectedTrackId)[slot];
  if (type) dropCue(type.id, reach);
}

export async function openLogFolder(backend: Services["backend"]): Promise<void> {
  try {
    await backend.openLogFolder();
  } catch (error) {
    const why = (error as BackendError).message;
    useSession.setState({
      notice: { kind: "info", key: "tools.logFolderFailed", values: { why } },
    });
  }
}

/** Opens the cue import, or says a track is needed first. */
export function requestImport(): void {
  if (editsLocked()) return;
  if (!useDocument.getState().selectedTrackId) {
    useSession.setState({ notice: { kind: "info", key: "import.needTrack" } });
    return;
  }
  useUi.setState({ importOpen: true });
}

/** Opens the cue export, or says there is nothing to export. */
export function requestExport(): void {
  if (useDocument.getState().document.cues.length === 0) {
    useSession.setState({ notice: { kind: "info", key: "export.noCues" } });
    return;
  }
  useUi.setState({ exportOpen: true });
}

export function showNoteOverlay(enabled: boolean): void {
  const current = useSettings.getState().settings.video.notesOverlay;
  if (current.enabled === enabled) return;
  void updateSection("video", { notesOverlay: { ...current, enabled } });
}

/** Shows the cue notes over the video, or stops showing them. */
export function toggleNoteOverlay(): void {
  showNoteOverlay(!useSettings.getState().settings.video.notesOverlay.enabled);
}

// Keys that open or start an edit. Show Mode turns them off before they do anything at all,
// so not even the playhead moves with a cue that cannot move.
const EDITING: ReadonlySet<Action> = new Set<Action>([
  "nudgeCuesBackSmall",
  "nudgeCuesForwardSmall",
  "nudgeCuesBackMedium",
  "nudgeCuesForwardMedium",
  "nudgeCuesBackLarge",
  "nudgeCuesForwardLarge",
  "snapCuesToPlayhead",
  "labelCue",
  "fadeCue",
  "deleteCues",
  "newTrack",
  "editTrack",
  "editAllTracks",
  "togglePerTrackVisibility",
  "resetToUsedTypes",
  "copyTypeVisibilityToAllTracks",
  "importCues",
  "loadTemplate",
  "undo",
  "redo",
  "dropCue1",
  "dropCue2",
  "dropCue3",
  "dropCue4",
  "dropCue5",
  "dropCue6",
  "dropCue7",
  "dropCue8",
  "dropCue9",
  "dropCue10",
]);

export function runAction(action: Action, reach: Reach): void {
  if (editsLocked() && EDITING.has(action)) return;
  const { transport, lifecycle } = reach;
  if (action === "openProject") void lifecycle.openProject();
  if (action === "openLogFolder") void openLogFolder(reach.backend);
  if (action === "openSettings") useUi.setState({ settingsOpen: true, settingsSection: null });
  if (action === "openAudioSettings") {
    useUi.setState({ settingsOpen: true, settingsSection: "audioOutput" });
  }
  if (useSession.getState().screen !== "project") return;

  const document = useDocument.getState();
  switch (action) {
    case "playPause":
      if (["playing", "starting"].includes(transport.getState().status)) transport.pause();
      else transport.play();
      break;
    case "nudgeBackSmall":
      nudge(reach, -1, "small");
      break;
    case "nudgeForwardSmall":
      nudge(reach, 1, "small");
      break;
    case "nudgeBackMedium":
      nudge(reach, -1, "medium");
      break;
    case "nudgeForwardMedium":
      nudge(reach, 1, "medium");
      break;
    case "nudgeBackLarge":
      nudge(reach, -1, "large");
      break;
    case "nudgeForwardLarge":
      nudge(reach, 1, "large");
      break;
    case "nudgeCuesBackSmall":
      nudgeCues(reach, -1, "small");
      break;
    case "nudgeCuesForwardSmall":
      nudgeCues(reach, 1, "small");
      break;
    case "nudgeCuesBackMedium":
      nudgeCues(reach, -1, "medium");
      break;
    case "nudgeCuesForwardMedium":
      nudgeCues(reach, 1, "medium");
      break;
    case "nudgeCuesBackLarge":
      nudgeCues(reach, -1, "large");
      break;
    case "nudgeCuesForwardLarge":
      nudgeCues(reach, 1, "large");
      break;
    case "previousCue":
      goToNeighbourCue(reach, -1);
      break;
    case "nextCue":
      goToNeighbourCue(reach, 1);
      break;
    case "snapCuesToPlayhead":
      snapToPlayhead(reach);
      break;
    case "labelCue":
      editActive(reach, "label");
      break;
    case "fadeCue":
      editActive(reach, "fade");
      break;
    case "deleteCues":
      document.removeCues(document.selectedCueIds);
      break;
    case "selectAllCues": {
      // What the cue list shows, so a search narrows it.
      const ids = shownCues().map((cue) => cue.id);
      document.selectCues(ids, ids[0] ?? null);
      break;
    }
    case "goToCue":
      useUi.setState({ goToCueOpen: true });
      break;
    case "findCue":
      findCue();
      break;
    case "toggleBreakdown": {
      const { breakdown } = useSettings.getState().settings.layout;
      void updateSection("layout", { breakdown: !breakdown });
      break;
    }
    case "toggleLabelOnCreate":
      toggleCueSetting("labelOnCreate");
      break;
    case "togglePauseWhileLabelling":
      toggleCueSetting("pauseWhileLabelling");
      break;
    case "toTrackStart":
      transport.seek(Number.NEGATIVE_INFINITY);
      break;
    case "toTrackEnd":
      transport.seek(Number.POSITIVE_INFINITY);
      break;
    case "setLoopStart":
      markLoop(reach, "a");
      break;
    case "setLoopEnd":
      markLoop(reach, "b");
      break;
    case "toggleLoop":
      switchLoop(reach);
      break;
    case "previousTrack":
      selectNeighbour(-1);
      break;
    case "nextTrack":
      selectNeighbour(1);
      break;
    case "toggleReturnToStart": {
      const on = useSettings.getState().settings.returnToStartOnStop;
      void updateSettings({ returnToStartOnStop: !on });
      break;
    }
    case "toggleLineUp":
      // Only what is shown: Show Mode leaves it, and locks the drag of the bars instead.
      toggleLineUp();
      break;
    case "toggleNoteOverlay":
      toggleNoteOverlay();
      break;
    case "toggleVideoWindow":
      void toggleVideoWindow(getVideoWindowControl());
      break;
    case "toggleShowMode":
      void setShowMode(!editsLocked());
      break;
    case "newTrack":
      useUi.setState({ trackDialog: { kind: "new" } });
      break;
    case "editTrack":
      if (document.selectedTrackId) {
        useUi.setState({ trackDialog: { kind: "edit", trackId: document.selectedTrackId } });
      }
      break;
    case "editAllTracks": {
      // The track dialog from the first track; its Previous and Next go through the rest.
      const first = document.document.tracks[0];
      if (first) useUi.setState({ trackDialog: { kind: "edit", trackId: first.id } });
      break;
    }
    case "togglePerTrackVisibility":
      document.setCueTypeVisibility(
        document.document.cueTypeVisibility === "perTrack" ? "project" : "perTrack",
      );
      break;
    case "resetToUsedTypes":
      document.resetToUsedTypes();
      break;
    case "copyTypeVisibilityToAllTracks":
      if (document.selectedTrackId)
        document.copyTypeVisibilityToAllTracks(document.selectedTrackId);
      break;
    case "save":
      void lifecycle.save();
      break;
    case "saveAs":
      void lifecycle.saveAs();
      break;
    case "importCues":
      requestImport();
      break;
    case "exportCues":
      requestExport();
      break;
    case "saveTemplate":
      useUi.setState({ saveTemplateOpen: true });
      break;
    case "loadTemplate":
      useUi.setState({ loadTemplateOpen: true });
      break;
    case "undo":
      document.undo();
      break;
    case "redo":
      document.redo();
      break;
    default:
      if (action.startsWith("dropCue")) dropOnSlot(action as DropAction, reach);
  }
}
