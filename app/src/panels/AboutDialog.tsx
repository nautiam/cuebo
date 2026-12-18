import { useTranslation } from "react-i18next";
import mark from "../assets/brand/cuebo-mark_nen-toi.svg";
import { Modal } from "../components/Modal";
import "./about.css";

// As in NOTICE, and not translated: it is a legal notice.
const COPYRIGHT = "Copyright (C) 2026 Hoang Anh Tuan";

export function AboutDialog({ onClose }: { onClose: () => void }) {
  const { t } = useTranslation();
  return (
    <Modal
      title={t("about.title")}
      onCancel={onClose}
      actions={
        <>
          <span className="spacer" />
          <button type="button" className="button button-primary" data-autofocus onClick={onClose}>
            {t("about.close")}
          </button>
        </>
      }
    >
      <div className="about-name">
        <img className="about-mark" src={mark} alt="" />
        <span>Cuebo</span>
      </div>
      <p className="about-version">{t("about.version", { version: __APP_VERSION__ })}</p>
      <p className="about-copyright">{COPYRIGHT}</p>
      <p>{t("about.license")}</p>
      <p>{t("about.warranty")}</p>
    </Modal>
  );
}
