import type { CSSProperties } from "react";
import { useTranslation } from "react-i18next";
import { type Countdown, countdown } from "../cues/countdown";
import { useCueSession } from "../cues/session";
import { formatCountdown, trackCues } from "../document/cueQueries";
import { useDocument } from "../document/store";
import { useTransportState } from "../transport/hooks";
import "./breakdown.css";

// The cue list of the track that is playing, as the list shows it.
export function useCountdown(): Countdown | null {
  const { trackId, positionSamples, sampleRate } = useTransportState();
  const doc = useDocument((state) => state.document);
  const solo = useCueSession((state) => state.solo);
  const track = doc.tracks.find((candidate) => candidate.id === trackId);
  if (!track) return null;
  return countdown(trackCues(doc, track.id, solo), positionSamples, sampleRate, track.frameRate);
}

// Close enough to the cue that the count takes on the type's colour.
const SOON_SECONDS = 5;

/** `strip`: a thin line under the video, instead of the large count. */
export function NextCue({ strip = false }: { strip?: boolean }) {
  const { t } = useTranslation();
  const times = useCountdown();
  const types = useDocument((state) => state.document.cueTypes);
  const next = times?.next ?? null;
  const type = next ? types.find((candidate) => candidate.id === next.cue.typeId) : undefined;
  if (!times) return null;

  return (
    <section
      className={strip ? "next-cue next-cue-strip" : "next-cue"}
      aria-label={t("nextCue.label")}
      data-soon={next && next.seconds < SOON_SECONDS ? "true" : undefined}
      style={{ "--type": type?.color ?? "var(--border)" } as CSSProperties}
    >
      {next ? (
        <>
          <div className="next-cue-name">
            <span className="next-cue-type">{type?.name}</span>
            {next.cue.number ? (
              <span className="next-cue-number tabular">{next.cue.number}</span>
            ) : null}
            {next.cue.label ? (
              <span className="next-cue-label" data-testid="next-cue-label">
                {next.cue.label}
              </span>
            ) : null}
          </div>
          <span className="next-cue-countdown tabular">{formatCountdown(next.seconds)}</span>
        </>
      ) : (
        <span className="next-cue-none">{t("nextCue.none")}</span>
      )}
    </section>
  );
}
