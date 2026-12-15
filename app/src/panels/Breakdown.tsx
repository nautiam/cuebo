import { type CSSProperties, useMemo } from "react";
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
import { useTimelineView } from "../timeline/viewStore";
import { useTransportState } from "../transport/hooks";
import "./breakdown.css";

function timecode(cue: Cue, track: Track): string {
  const frame = wrapFrame(cue.frame + track.offsetFrames, track.frameRate);
  return formatTimecode(timecodeFromFrameNumber(frame, track.frameRate));
}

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

  const goTo = (cue: Cue) => {
    if (!track) return;
    useDocument.getState().selectCues([cue.id], cue.id);
    const rate = transport.getState().sampleRate;
    transport.seek(sampleAtFrame(cue.frame, rate, track.frameRate));
  };

  return (
    <section className="breakdown" aria-label={t("breakdown.label")}>
      {!track ? (
        <p className="hint">{t("breakdown.noTrack")}</p>
      ) : lanes.length === 0 ? (
        <p className="hint">{t("breakdown.noTypes")}</p>
      ) : (
        <div className="breakdown-body">
          <ul className="breakdown-lanes">
            {lanes.map(({ type, marks }) => (
              <li
                key={type.id}
                className="breakdown-lane"
                aria-label={type.name}
                style={{ "--type": type.color } as CSSProperties}
              >
                <span className="breakdown-name" aria-hidden>
                  {type.name}
                </span>
                {marks.map((mark) => (
                  <button
                    key={mark.cue.id}
                    type="button"
                    tabIndex={-1}
                    className="breakdown-mark"
                    data-cue-id={mark.cue.id}
                    aria-pressed={mark.selected}
                    aria-label={[timecode(mark.cue, track), type.name, mark.cue.label]
                      .filter(Boolean)
                      .join(" ")}
                    style={{ transform: `translateX(${mark.x}px)` }}
                    onClick={() => goTo(mark.cue)}
                  >
                    {mark.fadeWidthPx > 0 ? (
                      <span className="breakdown-fade" style={{ width: mark.fadeWidthPx }} />
                    ) : null}
                  </button>
                ))}
              </li>
            ))}
          </ul>
          {view ? <Playhead view={view} /> : null}
        </div>
      )}
    </section>
  );
}
