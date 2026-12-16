import {
  type CSSProperties,
  memo,
  type PointerEvent as ReactPointerEvent,
  useCallback,
  useMemo,
  useRef,
  useState,
} from "react";
import type { Cue, Track } from "../backend/port";
import { useCueSession } from "../cues/session";
import { trackCues } from "../document/cueQueries";
import { editableCueIds, groupDelta } from "../document/cues";
import { useDocument } from "../document/store";
import { useSettings } from "../settings/store";
import { modKey } from "../shortcuts/platform";
import { editsLocked } from "../show/showMode";
import {
  formatTimecode,
  sampleAtFrame,
  timecodeFromFrameNumber,
  wrapFrame,
} from "../timecode/timecode";
import { frameDelta, markers, rangeBetween } from "./cueGeometry";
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
  /** Read when a drag starts, so the playhead moving does not draw the layer again. */
  playhead(): number;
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
export const CueLayer = memo(function CueLayer(props: CueLayerProps) {
  const { view, track, sampleRate, onEdit } = props;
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
  const typeNames = useMemo(
    () => new Map(doc.cueTypes.map((type) => [type.id, type.name])),
    [doc.cueTypes],
  );

  // The pins get one handler that keeps its identity, so a pin draws again only when it changes.
  const latest = useRef({ props, cues, follows });
  latest.current = { props, cues, follows };

  const press = useCallback((event: ReactPointerEvent, cue: Cue, locked: boolean) => {
    if (event.button !== 0) return;
    event.preventDefault();
    const { props: now, cues: listed, follows: following } = latest.current;
    const { view, track, sampleRate, maxFrame, onSeek } = now;
    const store = useDocument.getState();
    const id = cue.id;
    if (event.shiftKey) {
      const anchor = store.cueAnchorId ?? id;
      store.selectCues(rangeBetween(listed, anchor, id), anchor);
      return;
    }
    const mod = modKey(event);
    const wasSelected = store.selectedCueIds.includes(id);
    if (!mod && !wasSelected) store.selectCues([id], id);
    const group = wasSelected ? store.selectedCueIds : [id];
    const editable = locked || editsLocked() ? [] : editableCueIds(store.document, group);
    const moving = new Set(editable);
    const movingCues = store.document.cues.filter((other) => moving.has(other.id));
    const copy = event.altKey;
    const startX = event.clientX;
    const startSample = now.playhead();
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
        if (following !== move.ctrlKey) {
          seeked = true;
          onSeek(sampleAtFrame(cue.frame + delta, sampleRate, track.frameRate));
        }
      },
      (end) => {
        setDrag(null);
        if (end.type === "pointercancel") {
          if (seeked) onSeek(startSample);
          return;
        }
        const after = useDocument.getState();
        if (delta !== 0 && copy) {
          after.selectCues(after.copyCues(editable, delta, maxFrame));
        } else if (delta !== 0) {
          after.moveCues(editable, delta, maxFrame);
        } else if (mod) {
          const picked = after.selectedCueIds;
          after.selectCues(
            picked.includes(id) ? picked.filter((other) => other !== id) : [...picked, id],
            picked.includes(id) ? after.cueAnchorId : id,
          );
        } else if (wasSelected) {
          after.selectCues([id], id);
        }
      },
    );
  }, []);

  return (
    <div className="cue-layer">
      {shown.map((marker) => (
        <Pin
          // While a copy is dragged the original and the copy share an id, never a frame.
          key={`${marker.cue.id}:${marker.cue.frame}`}
          cue={marker.cue}
          track={track}
          typeName={typeNames.get(marker.cue.typeId) ?? ""}
          x={marker.x}
          fadeWidthPx={marker.fadeWidthPx}
          color={marker.color}
          selected={marker.selected}
          locked={marker.locked}
          onPress={press}
          onEdit={onEdit}
        />
      ))}
    </div>
  );
});

interface PinProps {
  cue: Cue;
  track: Track;
  typeName: string;
  x: number;
  fadeWidthPx: number;
  color: string;
  selected: boolean;
  locked: boolean;
  onPress(event: ReactPointerEvent, cue: Cue, locked: boolean): void;
  onEdit(cueId: string): void;
}

const Pin = memo(function Pin(props: PinProps) {
  const { cue, track, typeName, x, fadeWidthPx, color, selected, locked, onPress, onEdit } = props;
  const timecode = formatTimecode(
    timecodeFromFrameNumber(
      wrapFrame(cue.frame + track.offsetFrames, track.frameRate),
      track.frameRate,
    ),
  );
  return (
    <button
      type="button"
      tabIndex={-1}
      className="cue-marker"
      data-cue-id={cue.id}
      data-locked={locked ? "true" : undefined}
      aria-pressed={selected}
      aria-label={[timecode, typeName, cue.label].filter(Boolean).join(" ")}
      style={{ transform: `translateX(${x}px)`, "--marker": color } as CSSProperties}
      onPointerDown={(event) => onPress(event, cue, locked)}
      onDoubleClick={() => onEdit(cue.id)}
    >
      {fadeWidthPx > 0 ? <span className="cue-marker-fade" style={{ width: fadeWidthPx }} /> : null}
      <span className="cue-marker-line" />
      <span className="cue-marker-pin" />
    </button>
  );
});
