import { useTranslation } from "react-i18next";
import type { Track, VideoSlot } from "../backend/port";
import { Modal } from "../components/Modal";
import { useDocument } from "../document/store";
import { forgetPicked, useTrackMedia } from "../project/mediaCache";
import { useSession } from "../project/session";
import { useServices } from "../services";
import { editsLocked, useShowMode } from "../show/showMode";
import { trustSlotFile, VIDEO_SLOTS } from "../video/sources";
import "./tracks.css";
import { useUi } from "./ui";

/** Media 2 and 3 of a track whose file was not found when the project opened. */
export function useMissingVideos(track: Track | undefined): VideoSlot[] {
  const unverified = useSession((state) => state.unverifiedPaths);
  return VIDEO_SLOTS.filter((slot) => {
    const path = track?.media[slot]?.absolutePath;
    return path !== undefined && unverified.includes(path);
  });
}

export function RelinkDialog() {
  const trackId = useUi((state) => state.relinkTrackId);
  const track = useDocument((state) => state.document.tracks.find((t) => t.id === trackId));
  if (!track) return null;
  return <RelinkBody track={track} />;
}

function RelinkBody({ track }: { track: Track }) {
  const { t } = useTranslation();
  const { backend } = useServices();
  const locked = useShowMode((state) => state.on);
  const music = useTrackMedia(track.id);
  const videos = useMissingVideos(track);
  // The music row stays as it always was unless only videos are missing.
  const showMusic = videos.length === 0 || music.status === "missing";

  const close = () => useUi.setState({ relinkTrackId: null });
  const locateMusic = async () => {
    const [picked] = await backend.pickMediaFiles();
    if (!picked) return;
    // Show Mode may have come on while the file dialog was open.
    if (editsLocked()) return close();
    forgetPicked(picked);
    useSession.getState().trustPath(picked);
    useDocument.getState().setTrackMedia(track.id, picked);
    close();
  };
  const locateVideo = async (slot: VideoSlot) => {
    const picked = await backend.pickSlotFile();
    if (!picked) return;
    if (editsLocked()) return close();
    trustSlotFile(track.id, picked);
    // The offset and the hiding of the slot stay.
    useDocument.getState().setVideoSlot(track.id, slot, picked);
    close();
  };

  return (
    <Modal
      title={
        videos.length === 0
          ? t("relink.title", { name: track.name })
          : t("relink.titleFiles", { name: track.name })
      }
      onCancel={close}
      actions={
        <>
          <button type="button" className="button" onClick={close}>
            {t("unsaved.cancel")}
          </button>
          {showMusic ? (
            <button
              type="button"
              className="button button-primary"
              data-autofocus
              disabled={locked}
              onClick={() => void locateMusic()}
            >
              {t("relink.locate")}
            </button>
          ) : null}
        </>
      }
    >
      {t("relink.body")}
      {showMusic ? <span className="path">{track.media.main?.absolutePath}</span> : null}
      {videos.map((slot) => {
        const n = slot === "aux1" ? 2 : 3;
        return (
          <div key={slot} className="relink-video">
            <span>{t("video.slot", { n })}</span>
            <span className="path">{track.media[slot]?.absolutePath}</span>
            <button
              type="button"
              className="button"
              data-autofocus={showMusic ? undefined : true}
              disabled={locked}
              onClick={() =>
                void locateVideo(slot).catch((reason) => console.error("pick video", reason))
              }
            >
              {t("relink.locateVideo", { n })}
            </button>
          </div>
        );
      })}
      {locked ? <p className="hint">{t("showMode.locked")}</p> : null}
    </Modal>
  );
}
