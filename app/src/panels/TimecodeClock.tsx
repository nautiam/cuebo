import { useTranslation } from "react-i18next";
import { formatCountdown } from "../document/cueQueries";
import { useDocument } from "../document/store";
import { useSettings } from "../settings/store";
import { rateLabel } from "../timecode/labels";
import { formatTimecode, frameAtSample, timecodeFromFrameNumber } from "../timecode/timecode";
import { useTransportState } from "../transport/hooks";
import { useCountdown } from "./NextCue";
import "./transport.css";

function sinceText(seconds: number): string {
  const text = formatCountdown(seconds);
  return text === "0.0s" ? text : `-${text}`;
}

export function TimecodeClock() {
  const { t } = useTranslation();
  const { trackId, positionSamples, sampleRate } = useTransportState();
  const track = useDocument((state) => state.document.tracks.find((t) => t.id === trackId));
  const showCountdown = useSettings((state) => state.settings.cues.countdown);
  const times = useCountdown();
  const frame = track
    ? frameAtSample(positionSamples, sampleRate, track.frameRate) + track.offsetFrames
    : null;
  return (
    <div className="clock" role="timer" aria-label={t("clock.label")}>
      <div className="clock-time tabular">
        {track && frame !== null
          ? formatTimecode(timecodeFromFrameNumber(frame, track.frameRate))
          : "--:--:--:--"}
      </div>
      <div className="clock-rate">{track ? rateLabel(track.frameRate) : null}</div>
      {showCountdown && times ? (
        <dl className="clock-countdown tabular">
          <div>
            <dt>{t("clock.previous")}</dt>
            <dd>
              <span role="timer" aria-label={t("clock.sincePrevious")}>
                {times.previous ? sinceText(times.previous.seconds) : "–"}
              </span>
            </dd>
          </div>
          <div>
            <dt>{t("clock.next")}</dt>
            <dd>
              <span role="timer" aria-label={t("clock.toNext")}>
                {times.next ? formatCountdown(times.next.seconds) : "–"}
              </span>
            </dd>
          </div>
        </dl>
      ) : null}
    </div>
  );
}
