import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";
import { endOfTrackFor } from "../document/nextTrack";
import { useDocument } from "../document/store";
import { useTrackMedia } from "../project/mediaCache";
import { useServices } from "../services";
import { useSettings } from "../settings/store";
import { useShowMode } from "../show/showMode";
import { formatDuration, rateLabel } from "../timecode/labels";
import { formatTimecode, timecodeFromFrameNumber } from "../timecode/timecode";
import "./tracks.css";
import { useUi } from "./ui";

function channelsLabel(t: TFunction, channels: number): string {
  if (channels === 1) return t("details.mono");
  if (channels === 2) return t("details.stereo");
  return t("details.channels", { count: channels });
}

export function TrackDetails() {
  const { t } = useTranslation();
  const { backend } = useServices();
  const track = useDocument((state) =>
    state.document.tracks.find((candidate) => candidate.id === state.selectedTrackId),
  );
  const media = useTrackMedia(track?.id ?? null);
  const settings = useSettings((state) => state.settings);
  const locked = useShowMode((state) => state.on);
  if (!track) return <div className="center-hint">{t("details.empty")}</div>;

  const path = track.media.main?.absolutePath;
  const analysis = media.status === "ready" ? media.analysis : null;

  return (
    <dl className="details">
      <dt>{t("trackDialog.file")}</dt>
      <dd title={path}>{path ? backend.fileName(path) : t("details.noFile")}</dd>

      {media.status === "loading" ? (
        <>
          <dt />
          <dd className="details-status">{t("details.reading")}</dd>
        </>
      ) : null}
      {media.status === "error" ? (
        <>
          <dt />
          <dd className="details-status">{t(`errors.${media.error.code}`)}</dd>
        </>
      ) : null}
      {media.status === "missing" ? (
        <>
          <dt />
          <dd className="details-status">
            {t("details.missing")}
            <button
              type="button"
              className="button"
              disabled={locked}
              onClick={() => useUi.setState({ relinkTrackId: track.id })}
            >
              {t("relink.locate")}
            </button>
          </dd>
        </>
      ) : null}
      {analysis ? (
        <>
          <dt>{t("details.length")}</dt>
          <dd className="tabular">{formatDuration(analysis.frames / analysis.sampleRate)}</dd>
          <dt>{t("details.format")}</dt>
          <dd>
            {t("details.formatValue", {
              rate: analysis.sampleRate / 1000,
              channels: channelsLabel(t, analysis.channels),
            })}
          </dd>
        </>
      ) : null}

      {analysis?.ltcHint && track.ltcChannels.length === 0 && !locked ? (
        <>
          <dt />
          <dd className="details-status">
            <span>
              {analysis.ltcHint.rate
                ? t("details.ltcHint", {
                    channel: analysis.ltcHint.channel + 1,
                    timecode: formatTimecode(
                      timecodeFromFrameNumber(analysis.ltcHint.frame, analysis.ltcHint.rate),
                    ),
                    fps: Number(analysis.ltcHint.measuredFps.toFixed(3)),
                  })
                : t("details.ltcHintOther", {
                    channel: analysis.ltcHint.channel + 1,
                    fps: Number(analysis.ltcHint.measuredFps.toFixed(3)),
                  })}
            </span>
            <button
              type="button"
              className="button"
              onClick={() => useUi.setState({ ltcDialog: { trackIds: [track.id] } })}
            >
              {t("details.ltcUse")}
            </button>
          </dd>
        </>
      ) : null}

      <dt>{t("trackDialog.frameRate")}</dt>
      <dd>{rateLabel(track.frameRate)}</dd>
      <dt>{t("trackDialog.offset")}</dt>
      <dd className="tabular">
        {formatTimecode(timecodeFromFrameNumber(track.offsetFrames, track.frameRate))}
      </dd>
      <dt>{t("details.preRoll")}</dt>
      <dd className="tabular">{t("details.seconds", { count: track.preRollSeconds })}</dd>
      <dt>{t("endOfTrack.label")}</dt>
      <dd>{t(`endOfTrack.${endOfTrackFor(track, settings)}`)}</dd>
    </dl>
  );
}
