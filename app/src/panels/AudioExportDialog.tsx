import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  type AudioExportLayout,
  type BackendError,
  type EngineTrack,
  errorText,
  fileNameOf,
  type Track,
} from "../backend/port";
import { Modal } from "../components/Modal";
import { safeFileName } from "../exchange/exportRows";
import { useSession } from "../project/session";
import { useServices } from "../services";
import { useSettings } from "../settings/store";

export const SUFFIXES: Record<AudioExportLayout, string> = {
  ltcOnly: "LTC",
  ltcLeft: "LTC left",
  ltcRight: "LTC right",
};

function asError(reason: unknown): BackendError {
  if (typeof reason === "object" && reason !== null && "code" in reason) {
    return reason as BackendError;
  }
  return { code: "io", message: reason instanceof Error ? reason.message : String(reason) };
}

interface Props {
  layout: AudioExportLayout;
  track: Track;
  engineTrack: EngineTrack;
  onClose(): void;
}

/** Asks where to write, then writes the file while showing its progress. */
export function AudioExportDialog({ layout, track, engineTrack, onClose }: Props) {
  const { t } = useTranslation();
  const { backend } = useServices();
  const [fraction, setFraction] = useState(0);
  const [running, setRunning] = useState<string | null>(null);
  const [error, setError] = useState<BackendError | null>(null);
  const started = useRef(false);
  const alive = useRef(true);
  // Only a running export is cancelled when the dialog goes away.
  const phase = useRef<"picking" | "running" | "over">("picking");
  const close = useRef(onClose);
  close.current = onClose;

  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
      if (phase.current === "running") void backend.cancelAudioExport();
    };
  }, [backend]);

  // biome-ignore lint/correctness/useExhaustiveDependencies: one export per dialog
  useEffect(() => {
    if (started.current) return;
    started.current = true;
    void (async () => {
      const name = `${safeFileName(track.name, "Track")} ${SUFFIXES[layout]}.wav`;
      const picked = await backend.pickAudioSavePath(name);
      if (!picked || !alive.current) return close.current();
      // The system dialog asked about the name as typed; an ending added here was not asked about.
      const named = picked.toLowerCase().endsWith(".wav");
      const outPath = named ? picked : `${picked}.wav`;
      phase.current = "running";
      setRunning(fileNameOf(outPath));
      try {
        await backend.exportAudio(
          {
            track: engineTrack,
            layout,
            ltcLevelDbfs: useSettings.getState().settings.timecode.ltc.levelDb,
            outPath,
            overwrite: named,
          },
          (value) => alive.current && setFraction(value),
        );
        phase.current = "over";
        useSession.setState({
          notice: { kind: "info", key: "audioExport.done", values: { name: fileNameOf(outPath) } },
        });
        close.current();
      } catch (reason) {
        phase.current = "over";
        const failure = asError(reason);
        if (failure.code === "cancelled" || !alive.current) return close.current();
        setError(failure);
      }
    })();
  }, []);

  if (running === null) return null;
  // Every sample is written and the file is going to disk: too late to cancel.
  const flushing = fraction >= 1;
  const cancel = () => {
    if (!flushing) void backend.cancelAudioExport();
  };
  return (
    <Modal
      title={t("audioExport.title")}
      onCancel={error ? onClose : cancel}
      actions={
        error ? (
          <button type="button" className="button button-primary" data-autofocus onClick={onClose}>
            {t("audioExport.close")}
          </button>
        ) : (
          <button
            type="button"
            className="button"
            data-autofocus
            disabled={flushing}
            onClick={cancel}
          >
            {t("audioExport.cancel")}
          </button>
        )
      }
    >
      {error ? (
        <p className="field-error" role="alert">
          {error.code === "exists"
            ? t("audioExport.exists", { name: running })
            : errorText(
                error,
                // The shared tooLarge line is about tables.
                error.code === "tooLarge" ? t("audioExport.tooLarge") : t(`errors.${error.code}`),
              )}
        </p>
      ) : (
        <>
          <p>
            {flushing ? t("audioExport.flushing") : t("audioExport.writing", { name: running })}
          </p>
          <progress
            aria-label={t("audioExport.progress")}
            max={1}
            value={fraction}
            style={{ width: "100%" }}
          />
        </>
      )}
    </Modal>
  );
}
