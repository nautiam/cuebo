import { useTranslation } from "react-i18next";
import { useDocument } from "../document/store";
import { rateLabel } from "../timecode/labels";
import { formatTimecode, frameAtSample, timecodeFromFrameNumber } from "../timecode/timecode";
import { useTransportState } from "../transport/hooks";
import "./transport.css";

export function TimecodeClock() {
  const { t } = useTranslation();
  const { trackId, positionSamples, sampleRate } = useTransportState();
  const track = useDocument((state) => state.document.tracks.find((t) => t.id === trackId));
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
    </div>
  );
}
