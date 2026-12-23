import {
  memo,
  type MouseEvent as ReactMouseEvent,
  type PointerEvent as ReactPointerEvent,
  type RefObject,
  useCallback,
  useImperativeHandle,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import type { Cue, Track } from "../backend/port";
import { tellSkipped } from "../cues/clipboard";
import { useCueSession } from "../cues/session";
import { trackCues } from "../document/cueQueries";
import { copyLanding, editableCueIds, moveDelta } from "../document/cues";
import { followerOrder } from "../document/followers";
import { useDocument } from "../document/store";
import { useSettings } from "../settings/store";
import { modKey } from "../shortcuts/platform";
import { editsLocked } from "../show/showMode";
import { sampleAtFrame } from "../timecode/timecode";
import { frameDelta, type Marker, markers, pinAt, rangeBetween } from "./cueGeometry";
import { type View, xAtSample } from "./geometry";
import { trackPointer } from "./hooks";
import { type PinLink, paintPins, prepare, readTheme } from "./paint";

interface Drag {
  ids: ReadonlySet<string>;
  delta: number;
  copy: boolean;
}

/** What the waveform under the pins asks of them, since the pins themselves take no events. */
export interface CuePins {
  /** Takes a press that lands on a pin; false leaves it to the waveform. */
  press(event: ReactPointerEvent): boolean;
  edit(event: ReactMouseEvent): void;
  hover(event: ReactPointerEvent): void;
  leave(event: ReactPointerEvent): void;
}

/** The handlers for the element under the pins; a press on no pin goes to `onMiss`. */
export function pinEvents(
  pins: RefObject<CuePins | null>,
  onMiss: (event: ReactPointerEvent) => void,
) {
  return {
    onPointerDown: (event: ReactPointerEvent) => {
      if (!pins.current?.press(event)) onMiss(event);
    },
    onPointerMove: (event: ReactPointerEvent) => pins.current?.hover(event),
    onPointerLeave: (event: ReactPointerEvent) => pins.current?.leave(event),
    onDoubleClick: (event: ReactMouseEvent) => pins.current?.edit(event),
  };
}

export interface CueLayerProps {
  view: View;
  track: Track;
  sampleRate: number;
  maxFrame: number;
  height: number;
  pixelRatio: number;
  pins: RefObject<CuePins | null>;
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

/** The cues of the selected track, drawn as pins over the waveform. */
export const CueLayer = memo(function CueLayer(props: CueLayerProps) {
  const { view, track, sampleRate, height, pixelRatio } = props;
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
  // Each follower is joined to the cue before it of its type, which the document already placed.
  // Only types with a follower are ordered, and only again when one of their cues is dragged.
  const linked = useMemo(() => {
    const types = new Set(cues.filter((cue) => cue.trigger !== null).map((cue) => cue.typeId));
    return types.size === 0 ? [] : cues.filter((cue) => types.has(cue.typeId));
  }, [cues]);
  const linkDrag = drag && linked.some((cue) => drag.ids.has(cue.id)) ? drag : null;
  const anchors = useMemo(() => {
    const byType = new Map<string, Cue[]>();
    for (const cue of shifted(linked, linkDrag)) {
      const group = byType.get(cue.typeId);
      if (group) group.push(cue);
      else byType.set(cue.typeId, [cue]);
    }
    const found = new Map<string, Cue>();
    for (const group of byType.values()) {
      const ordered = followerOrder(group);
      for (let i = 1; i < ordered.length; i += 1) {
        const cue = ordered[i] as Cue;
        if (cue.trigger !== null) found.set(`${cue.id}:${cue.frame}`, ordered[i - 1] as Cue);
      }
    }
    return found;
  }, [linked, linkDrag]);
  const links = useMemo((): PinLink[] => {
    if (anchors.size === 0) return [];
    const xOf = (cue: Cue) =>
      xAtSample(view, sampleAtFrame(cue.frame, sampleRate, track.frameRate));
    return shown.flatMap((marker) => {
      const anchor = anchors.get(`${marker.cue.id}:${marker.cue.frame}`);
      if (!anchor) return [];
      const from = xOf(anchor);
      const width = Math.abs(marker.x - from);
      // Unseen under a pixel; zoomed out, thousands of them slowed every edit of the track.
      if (width < 1) return [];
      return [{ left: Math.min(from, marker.x), width, color: marker.color }];
    });
  }, [anchors, shown, view, sampleRate, track.frameRate]);

  const canvas = useRef<HTMLCanvasElement>(null);
  // What is on the canvas now, to hit-test against just as it was drawn.
  const drawn = useRef<{ pins: readonly Marker[]; pixelRatio: number }>({
    pins: [],
    pixelRatio: 1,
  });
  // Where the pointer last was over the waveform, so a pin that moves from under it or comes
  // under it changes the cursor without the mouse moving.
  const pointer = useRef<{ clientX: number; over: HTMLElement } | null>(null);
  const showCursor = useCallback(() => {
    const at = pointer.current;
    if (!at) return;
    const left = canvas.current?.getBoundingClientRect().left ?? 0;
    const hit = pinAt(drawn.current.pins, at.clientX - left, drawn.current.pixelRatio);
    const cursor = hit ? (hit.locked ? "default" : "ew-resize") : "";
    if (at.over.style.cursor !== cursor) at.over.style.cursor = cursor;
  }, []);
  // A type's colour comes in `shown`, the theme's text colour is read again at each drawing.
  useLayoutEffect(() => {
    drawn.current = { pins: shown, pixelRatio };
    if (!drag) showCursor();
    const element = canvas.current;
    if (!element) return;
    const context = prepare(element, view.widthPx, height, pixelRatio);
    if (context) paintPins(context, { height, pixelRatio, pins: shown, links }, readTheme(element));
  }, [shown, links, view.widthPx, height, pixelRatio, drag, showCursor]);

  const latest = useRef({ props, cues, follows });
  latest.current = { props, cues, follows };

  const press = useCallback((event: ReactPointerEvent, cue: Cue, locked: boolean) => {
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
    const copy = event.altKey;
    const startX = event.clientX;
    const startSample = now.playhead();
    let seeked = false;
    let delta = 0;

    trackPointer(
      (move) => {
        if (moving.size === 0) return;
        const wanted = frameDelta(view, sampleRate, track.frameRate, startX, move.clientX);
        // A move also stops where a follow-on cue it pushes meets the end; a copy pushes none.
        const copies = copy ? copyLanding(store.document, group, wanted, maxFrame) : null;
        const next = copies?.delta ?? moveDelta(store.document, editable, wanted, maxFrame);
        if (next === delta) return;
        delta = next;
        const ids = copies ? new Set(copies.landing.map((one) => one.id)) : moving;
        setDrag({ ids, delta, copy });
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
          const { ids, skipped } = after.copyCues(group, delta, maxFrame);
          if (ids.length > 0) after.selectCues(ids);
          tellSkipped(skipped);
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

  useImperativeHandle(props.pins, (): CuePins => {
    const pinUnder = (clientX: number) => {
      const left = canvas.current?.getBoundingClientRect().left ?? 0;
      return pinAt(drawn.current.pins, clientX - left, drawn.current.pixelRatio);
    };
    return {
      press(event) {
        const hit = event.button === 0 ? pinUnder(event.clientX) : null;
        if (hit) press(event, hit.cue, hit.locked);
        return hit !== null;
      },
      edit(event) {
        const hit = pinUnder(event.clientX);
        if (hit) latest.current.props.onEdit(hit.cue.id);
      },
      hover(event) {
        pointer.current = { clientX: event.clientX, over: event.currentTarget as HTMLElement };
        // Held down, the pointer keeps the cursor it pressed with.
        if (event.buttons === 0) showCursor();
      },
      leave(event) {
        pointer.current = null;
        (event.currentTarget as HTMLElement).style.cursor = "";
      },
    };
  }, [press, showCursor]);

  return (
    <div className="cue-layer" aria-hidden="true">
      <canvas ref={canvas} className="cue-canvas" />
    </div>
  );
});
