import {
  type CSSProperties,
  memo,
  type PointerEvent as ReactPointerEvent,
  useCallback,
  useMemo,
  useRef,
} from "react";
import { useTranslation } from "react-i18next";
import type { Cue, Track } from "../backend/port";
import { useCueSession } from "../cues/session";
import { shownTypes, trackCues } from "../document/cueQueries";
import { useDocument } from "../document/store";
import { useServices } from "../services";
import {
  formatTimecode,
  sampleAtFrame,
  timecodeFromFrameNumber,
  wrapFrame,
} from "../timecode/timecode";
import { type Marker, markers } from "../timeline/cueGeometry";
import { type View, xAtSample } from "../timeline/geometry";
import { cuesBetween, selectPicked, useMarquee } from "../timeline/marquee";
import { useTimelineView } from "../timeline/viewStore";
import { useTransportState } from "../transport/hooks";
import "./breakdown.css";

function timecode(cue: Cue, track: Track): string {
  const frame = wrapFrame(cue.frame + track.offsetFrames, track.frameRate);
  return formatTimecode(timecodeFromFrameNumber(frame, track.frameRate));
}

interface MarkProps {
  cue: Cue;
  track: Track;
  typeName: string;
  x: number;
  fadeWidthPx: number;
  widthPx: number;
  selected: boolean;
  onGo(cue: Cue): void;
}

const Mark = memo(function Mark({
  cue,
  track,
  typeName,
  x,
  fadeWidthPx,
  widthPx,
  selected,
  onGo,
}: MarkProps) {
  // Held a page either side of the view, as xNearView holds an x: a deep zoom puts a long fade's
  // ends past the ~33.5M px a browser lays out. Off by a page, the mark itself stays unseen.
  const start = Math.max(x, -widthPx);
  const end = Math.min(x + fadeWidthPx, 2 * widthPx);
  // How far down the slope is at an edge, so the cut triangle keeps it.
  const down = (edge: number) => (100 * (edge - x)) / fadeWidthPx;
  const cut =
    fadeWidthPx > 0 && (start > x || end < x + fadeWidthPx)
      ? { clipPath: `polygon(0 ${down(start)}%, 100% ${down(end)}%, 100% 100%, 0 100%)` }
      : null;
  return (
    <button
      type="button"
      tabIndex={-1}
      className="breakdown-mark"
      data-cue-id={cue.id}
      aria-pressed={selected}
      aria-label={[timecode(cue, track), typeName, cue.label].filter(Boolean).join(" ")}
      style={{ transform: `translateX(${start}px)` }}
      onClick={() => onGo(cue)}
    >
      {fadeWidthPx > 0 ? (
        <span className="breakdown-fade" style={{ width: end - start, ...cut }} />
      ) : null}
    </button>
  );
});

// Only this line re-renders as the playhead moves.
function Playhead({ view }: { view: View }) {
  const { positionSamples } = useTransportState();
  const x = xAtSample(view, positionSamples);
  if (x < 0 || x > view.widthPx) return null;
  return <div className="breakdown-playhead" style={{ transform: `translateX(${x}px)` }} />;
}

/** One lane per shown cue type, lined up with the waveform above it. */
export function Breakdown() {
  const { t } = useTranslation();
  const { transport } = useServices();
  const doc = useDocument((state) => state.document);
  const trackId = useDocument((state) => state.selectedTrackId);
  const selected = useDocument((state) => state.selectedCueIds);
  const solo = useCueSession((state) => state.solo);
  const { view, sampleRate } = useTimelineView();
  const track = doc.tracks.find((candidate) => candidate.id === trackId);

  const lanes = useMemo(() => {
    const types = shownTypes(doc, trackId).filter(
      (type) => solo === null || solo.includes(type.id),
    );
    const byType = new Map<string, Marker[]>(types.map((type) => [type.id, []]));
    if (view && track) {
      const cues = trackCues(doc, track.id, solo);
      for (const marker of markers(
        cues,
        doc.cueTypes,
        view,
        sampleRate,
        track.frameRate,
        selected,
      )) {
        byType.get(marker.cue.typeId)?.push(marker);
      }
    }
    return types.map((type) => ({ type, marks: byType.get(type.id) ?? [] }));
  }, [doc, solo, view, track, sampleRate, selected, trackId]);

  // One handler for every mark, keeping its identity, so a mark draws again only when it changes.
  const latest = useRef({ track, transport });
  latest.current = { track, transport };
  const goTo = useCallback((cue: Cue) => {
    const { track: shown, transport: audio } = latest.current;
    if (!shown) return;
    useDocument.getState().selectCues([cue.id], cue.id);
    const rate = audio.getState().sampleRate;
    audio.seek(sampleAtFrame(cue.frame, rate, shown.frameRate));
  }, []);

  // A box selects the cues in the rows it touches, between its left and right edges.
  const body = useRef<HTMLDivElement>(null);
  const lanesRef = useRef<HTMLUListElement>(null);
  const marquee = useMarquee({
    area: body,
    view,
    owner: () => useDocument.getState().selectedTrackId,
    // A click on an empty lane does nothing.
    onClick: () => {},
    onDone: (sweep, add) => {
      const { track: current } = latest.current;
      const area = body.current;
      const list = lanesRef.current;
      if (!current || !area || !list) return;
      const top = area.getBoundingClientRect().top;
      const touched = new Set<string>();
      for (const lane of list.querySelectorAll<HTMLElement>(".breakdown-lane")) {
        const rect = lane.getBoundingClientRect();
        const laneTop = rect.top - top;
        const laneBottom = laneTop + rect.height;
        if (laneBottom > sweep.top && laneTop < sweep.bottom && lane.dataset.typeId) {
          touched.add(lane.dataset.typeId);
        }
      }
      const state = useDocument.getState();
      const cues = trackCues(state.document, current.id, useCueSession.getState().solo).filter(
        (cue) => touched.has(cue.typeId),
      );
      const rate = useTimelineView.getState().sampleRate;
      selectPicked(
        cuesBetween(cues, rate, current.frameRate, sweep.fromSample, sweep.toSample),
        add,
      );
    },
  });
  const press = (event: ReactPointerEvent) => {
    if ((event.target as Element).closest(".breakdown-mark")) return;
    marquee.press(event);
  };

  return (
    <section className="breakdown" aria-label={t("breakdown.label")}>
      {!track ? (
        <p className="hint">{t("breakdown.noTrack")}</p>
      ) : lanes.length === 0 ? (
        <p className="hint">{t("breakdown.noTypes")}</p>
      ) : (
        <div className="breakdown-body" ref={body}>
          <ul className="breakdown-lanes" ref={lanesRef} onPointerDown={press}>
            {lanes.map(({ type, marks }) => (
              <li
                key={type.id}
                className="breakdown-lane"
                data-type-id={type.id}
                aria-label={type.name}
                style={{ "--type": type.color } as CSSProperties}
              >
                <span className="breakdown-name" aria-hidden>
                  {type.name}
                </span>
                {marks.map((mark) => (
                  <Mark
                    key={mark.cue.id}
                    cue={mark.cue}
                    track={track}
                    typeName={type.name}
                    x={mark.x}
                    fadeWidthPx={mark.fadeWidthPx}
                    widthPx={view?.widthPx ?? 0}
                    selected={mark.selected}
                    onGo={goTo}
                  />
                ))}
              </li>
            ))}
          </ul>
          {view ? <Playhead view={view} /> : null}
          {marquee.element}
        </div>
      )}
    </section>
  );
}
