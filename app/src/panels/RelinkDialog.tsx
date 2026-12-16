import { useTranslation } from "react-i18next";
import { Modal } from "../components/Modal";
import { useDocument } from "../document/store";
import { forgetMedia } from "../project/mediaCache";
import { useSession } from "../project/session";
import { useServices } from "../services";
import { editsLocked, useShowMode } from "../show/showMode";
import "./tracks.css";
import { useUi } from "./ui";

export function RelinkDialog() {
  const { t } = useTranslation();
  const { backend } = useServices();
  const trackId = useUi((state) => state.relinkTrackId);
  const track = useDocument((state) => state.document.tracks.find((t) => t.id === trackId));
  const locked = useShowMode((state) => state.on);
  if (!track) return null;

  const close = () => useUi.setState({ relinkTrackId: null });
  const locate = async () => {
    const [picked] = await backend.pickMediaFiles();
    if (!picked) return;
    // Show Mode may have come on while the file dialog was open.
    if (editsLocked()) return close();
    forgetMedia(picked);
    useSession.getState().trustPath(picked);
    useDocument.getState().setTrackMedia(track.id, picked);
    close();
  };

  return (
    <Modal
      title={t("relink.title", { name: track.name })}
      onCancel={close}
      actions={
        <>
          <button type="button" className="button" onClick={close}>
            {t("unsaved.cancel")}
          </button>
          <button
            type="button"
            className="button button-primary"
            data-autofocus
            disabled={locked}
            onClick={() => void locate()}
          >
            {t("relink.locate")}
          </button>
        </>
      }
    >
      {t("relink.body")}
      <span className="path">{track.media.main?.absolutePath}</span>
      {locked ? <p className="hint">{t("showMode.locked")}</p> : null}
    </Modal>
  );
}
