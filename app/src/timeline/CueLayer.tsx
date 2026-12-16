import {
  type CSSProperties,
  type PointerEvent as ReactPointerEvent,
  useMemo,
  useState,
} from "react";
import type { Cue, Track } from "../backend/port";
import { useCueSession } from "../cues/session";
import { trackCues } from "../document/cueQueries";
import { editableCueIds, groupDelta } from "../document/cues";
import { useDocument } from "../document/store";
import { useSettings } from "../settings/store";
import { modKey } from "../shortcuts/platform";
import {
  formatTimecode,
  sampleAtFrame,
  timecodeFromFrameNumber,
  wrapFrame,
} from "../timecode/timecode";
import { frameDelta, type Marker, markers, rangeBetween } from "./cueGeometry";
import type { View } from "./geometry";
import { trackPointer } from "./hooks";

interface Drag {
  ids: ReadonlySet<string>;
  delta: number;
  copy: boolean;
}

export interface CueLayerProps {
  view: View;
  track: Track;
  sampleRate: number;
  maxFrame: number;
  positionSamples: number;
  onSeek(sample: number): void;
  onEdit(cueId: string): void;
}

function shifted(cues: readonly Cue[], drag: Drag | null): Cue[] {
  if (!drag || drag.delta === 0) return [...cues];
  const moved = cues
    .filter((cue) => drag.ids.has(cue.id))
    .map((cue) => ({ ...cue, frame: cue.frame + drag.delta }));
  const rest = drag.copy ? cues : cues.filter((cue) => !drag.ids.has(cue.id));
  return [...rest, ...moved].sort((a, b) => a.frame - b.frame);
}

/** The cues of the selected track as pins over the waveform; the gaps let clicks through. */
export function CueLayer(props: CueLayerProps) {
  const { view, track, sampleRate, maxFrame, positionSamples, onSeek, onEdit } = props;
  const doc = useDocument((state) => state.document);
  const selectedIds = useDocument((state) => state.selectedCueIds);
  const solo = useCueSession((state) => state.solo);
  const follows = useSettings((state) => state.settings.cues.playheadFollowsDrag);
  const [drag, setDrag] = useState<Drag | null>(null);

  const cues = useMemo(() => trackCues(doc, track.id, solo), [doc, track.id, solo]);
  const shown = useMemo(
    () =>
      markers(shifted(cues, drag), doc.cueTypes, view, sampleRate, track.frameRate, selectedIds),
    [cues, drag, doc.cueTypes, view, sampleRate, track.frameRate, selectedIds],
  );

  const press = (event: ReactPointerEvent, marker: Marker) => {
    if (event.button !== 0) return;
    event.preventDefault();
    const store = useDocument.getState();
    const id = marker.cue.id;
    if (event.shiftKey) {
      const anchor = store.cueAnchorId ?? id;
      store.selectCues(rangeBetween(cues, anchor, id), anchor);
      return;
    }
    const mod = modKey(event);
    const wasSelected = store.selectedCueIds.includes(id);
    if (!mod && !wasSelected) store.selectCues([id], id);
    const group = wasSelected ? store.selectedCueIds : [id];
    const editable = marker.locked ? [] : editableCueIds(store.document, group);
    const moving = new Set(editable);
    const movingCues = store.document.cues.filter((cue) => moving.has(cue.id));
    const copy = event.altKey;
    const startX = event.clientX;
    const startSample = positionSamples;
    let seeked = false;
    let delta = 0;

    trackPointer(
      (move) => {
        if (moving.size === 0) return;
        const wanted = frameDelta(view, sampleRate, track.frameRate, startX, move.clientX);
        const next = groupDelta(movingCues, wanted, maxFrame);
        if (next === delta) return;
        delta = next;
        setDrag({ ids: moving, delta, copy });
        if (follows !== move.ctrlKey) {
          seeked = true;
          onSeek(sampleAtFrame(marker.cue.frame + delta, sampleRate, track.frameRate));
        }
      },
      (end) => {
        setDrag(null);
        if (end.type === "pointercancel") {
          if (seeked) onSeek(startSample);
          return;
        }
        const now = useDocument.getState();
        if (delta !== 0 && copy) {
          now.selectCues(now.copyCues(editable, delta, maxFrame));
        } else if (delta !== 0) {
          now.moveCues(editable, delta, maxFrame);
        } else if (mod) {
          const picked = now.selectedCueIds;
          now.selectCues(
            picked.includes(id) ? picked.filter((other) => other !== id) : [...picked, id],
            picked.includes(id) ? now.cueAnchorId : id,
          );
        } else if (wasSelected) {
          now.selectCues([id], id);
        }
      },
    );
  };

  const typeName = (cue: Cue) => doc.cueTypes.find((type) => type.id === cue.typeId)?.name ?? "";
  const timecode = (cue: Cue) =>
    formatTimecode(
      timecodeFromFrameNumber(
        wrapFrame(cue.frame + track.offsetFrames, track.frameRate),
        track.frameRate,
      ),
    );

  return (
    <div className="cue-layer">
      {shown.map((marker) => (
        <button
          // While a copy is dragged the original and the copy share an id, never a frame.
          key={`${marker.cue.id}:${marker.cue.frame}`}
          type="button"
          tabIndex={-1}
          className="cue-marker"
          data-cue-id={marker.cue.id}
          data-locked={marker.locked ? "true" : undefined}
          aria-pressed={marker.selected}
          aria-label={[timecode(marker.cue), typeName(marker.cue), marker.cue.label]
            .filter(Boolean)
            .join(" ")}
          style={
            { transform: `translateX(${marker.x}px)`, "--marker": marker.color } as CSSProperties
          }
          onPointerDown={(event) => press(event, marker)}
          onDoubleClick={() => onEdit(marker.cue.id)}
        >
          {marker.fadeWidthPx > 0 ? (
            <span className="cue-marker-fade" style={{ width: marker.fadeWidthPx }} />
          ) : null}
          <span className="cue-marker-line" />
          <span className="cue-marker-pin" />
        </button>
      ))}
    </div>
  );
}
