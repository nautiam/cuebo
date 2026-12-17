import {
  type CSSProperties,
  memo,
  type PointerEvent as ReactPointerEvent,
  useCallback,
  useMemo,
  useRef,
  useState,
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
import { type Box, cuesBetween, Marquee, selectPicked, trackMarquee } from "../timeline/marquee";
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
  selected: boolean;
  onGo(cue: Cue): void;
}

const Mark = memo(function Mark({
  cue,
  track,
  typeName,
  x,
  fadeWidthPx,
  selected,
  onGo,
}: MarkProps) {
  return (
    <button
      type="button"
      tabIndex={-1}
      className="breakdown-mark"
      data-cue-id={cue.id}
      aria-pressed={selected}
      aria-label={[timecode(cue, track), typeName, cue.label].filter(Boolean).join(" ")}
      style={{ transform: `translateX(${x}px)` }}
      onClick={() => onGo(cue)}
    >
      {fadeWidthPx > 0 ? <span className="breakdown-fade" style={{ width: fadeWidthPx }} /> : null}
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
    const types = shownTypes(doc).filter((type) => solo === null || solo.includes(type.id));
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
  }, [doc, solo, view, track, sampleRate, selected]);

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
  const [box, setBox] = useState<Box | null>(null);
  const body = useRef<HTMLDivElement>(null);
  const lanesRef = useRef<HTMLUListElement>(null);
  const press = (event: ReactPointerEvent) => {
    const area = body.current;
    const list = lanesRef.current;
    if (event.button !== 0 || !area || !list) return;
    if ((event.target as Element).closest(".breakdown-mark")) return;
    trackMarquee(event, area, {
      onDraw: setBox,
      onClick: () => {},
      onDone: (drawn, add) => {
        const { view: shown, sampleRate: rate } = useTimelineView.getState();
        const { track: current } = latest.current;
        if (!shown || !current) return;
        const top = area.getBoundingClientRect().top;
        const touched = new Set<string>();
        for (const lane of list.querySelectorAll<HTMLElement>(".breakdown-lane")) {
          const rect = lane.getBoundingClientRect();
          const laneTop = rect.top - top;
          const laneBottom = laneTop + rect.height;
          if (laneBottom > drawn.top && laneTop < drawn.bottom && lane.dataset.typeId) {
            touched.add(lane.dataset.typeId);
          }
        }
        const state = useDocument.getState();
        const cues = trackCues(state.document, current.id, useCueSession.getState().solo).filter(
          (cue) => touched.has(cue.typeId),
        );
        selectPicked(
          cuesBetween(cues, shown, rate, current.frameRate, drawn.left, drawn.right),
          add,
        );
      },
    });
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
                    selected={mark.selected}
                    onGo={goTo}
                  />
                ))}
              </li>
            ))}
          </ul>
          {view ? <Playhead view={view} /> : null}
          {box ? <Marquee box={box} /> : null}
        </div>
      )}
    </section>
  );
}
