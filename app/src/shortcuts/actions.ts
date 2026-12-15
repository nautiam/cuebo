import { useDocument } from "../document/store";
import { useUi } from "../panels/ui";
import { useSession } from "../project/session";
import type { Services } from "../services";
import { updateSettings, useSettings } from "../settings/store";
import { frameAtSample, nominalFps, sampleAtFrame } from "../timecode/timecode";
import type { Action } from "./keymap";

const NUDGE_FRAMES = { Small: 1, Medium: 10 } as const;
const NUDGE_LARGE_SECONDS = 5;

type Reach = Pick<Services, "transport" | "lifecycle">;

// Steps are counted in frames, so the playhead always lands on a frame boundary.
function nudge({ transport }: Reach, direction: 1 | -1, size: "Small" | "Medium" | "Large"): void {
  const { trackId, positionSamples, sampleRate } = transport.getState();
  const track = useDocument.getState().document.tracks.find((t) => t.id === trackId);
  if (!track) return;
  const rate = track.frameRate;
  const frames = size === "Large" ? NUDGE_LARGE_SECONDS * nominalFps(rate) : NUDGE_FRAMES[size];
  const frame = frameAtSample(positionSamples, sampleRate, rate) + direction * frames;
  transport.seek(sampleAtFrame(frame, sampleRate, rate));
}

function selectNeighbour(step: 1 | -1): void {
  const { document, selectedTrackId, selectTrack } = useDocument.getState();
  const index = document.tracks.findIndex((track) => track.id === selectedTrackId);
  const neighbour = document.tracks[index + step];
  if (index >= 0 && neighbour) selectTrack(neighbour.id);
}

export function runAction(action: Action, reach: Reach): void {
  const { transport, lifecycle } = reach;
  if (action === "openProject") void lifecycle.openProject();
  if (action === "openSettings") useUi.setState({ settingsOpen: true });
  if (useSession.getState().screen !== "project") return;

  const document = useDocument.getState();
  switch (action) {
    case "playPause":
      if (transport.getState().status === "playing") transport.pause();
      else transport.play();
      break;
    case "nudgeBackSmall":
      nudge(reach, -1, "Small");
      break;
    case "nudgeForwardSmall":
      nudge(reach, 1, "Small");
      break;
    case "nudgeBackMedium":
      nudge(reach, -1, "Medium");
      break;
    case "nudgeForwardMedium":
      nudge(reach, 1, "Medium");
      break;
    case "nudgeBackLarge":
      nudge(reach, -1, "Large");
      break;
    case "nudgeForwardLarge":
      nudge(reach, 1, "Large");
      break;
    case "toTrackStart":
      transport.seek(Number.NEGATIVE_INFINITY);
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
    case "newTrack":
      useUi.setState({ trackDialog: { kind: "new" } });
      break;
    case "editTrack":
      if (document.selectedTrackId) {
        useUi.setState({ trackDialog: { kind: "edit", trackId: document.selectedTrackId } });
      }
      break;
    case "save":
      void lifecycle.save();
      break;
    case "saveAs":
      void lifecycle.saveAs();
      break;
    case "undo":
      document.undo();
      break;
    case "redo":
      document.redo();
      break;
  }
}
