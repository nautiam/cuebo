import { isShown } from "../document/cueQueries";
import { findCueAt } from "../document/cues";
import { useDocument } from "../document/store";
import type { Services } from "../services";
import { useSettings } from "../settings/store";
import { editsLocked } from "../show/showMode";
import { playheadFrame, selectedTrackBounds } from "./bounds";
import { beginEdit, useCueSession } from "./session";

/** Drops a cue at the playhead and selects it; a cue of that type already there is selected instead. */
export function dropCue(typeId: string, reach: Pick<Services, "transport">): string | null {
  if (editsLocked()) return null;
  const bounds = selectedTrackBounds();
  if (!bounds) return null;
  const store = useDocument.getState();
  const type = store.document.cueTypes.find((candidate) => candidate.id === typeId);
  const solo = useCueSession.getState().solo;
  const trackId = bounds.track.id;
  if (!type || !isShown(store.document, trackId, typeId) || type.locked) return null;
  if (solo !== null && !solo.includes(typeId)) return null;

  const frame = playheadFrame(reach.transport, bounds);
  const existing = findCueAt(store.document, trackId, typeId, frame);
  if (existing) {
    store.selectCues([existing.id], existing.id);
    return existing.id;
  }
  const { defaultFadeSeconds, labelOnCreate } = useSettings.getState().settings.cues;
  const [id] = store.addCues([{ trackId, typeId, frame, fadeUp: defaultFadeSeconds }]);
  if (!id) return null;
  useDocument.getState().selectCues([id], id);
  if (labelOnCreate) beginEdit(id, "label", reach);
  return id;
}
