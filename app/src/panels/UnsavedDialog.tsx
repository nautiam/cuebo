import { useTranslation } from "react-i18next";
import { Modal } from "../components/Modal";
import { useSession } from "../project/session";

export function UnsavedDialog() {
  const { t } = useTranslation();
  const unsaved = useSession((state) => state.unsaved);
  if (!unsaved) return null;
  return (
    <Modal
      title={t("unsaved.title", { name: unsaved.name })}
      onCancel={() => unsaved.answer("cancel")}
      actions={
        <>
          <button type="button" className="button" onClick={() => unsaved.answer("discard")}>
            {t("unsaved.discard")}
          </button>
          <span className="spacer" />
          <button type="button" className="button" onClick={() => unsaved.answer("cancel")}>
            {t("unsaved.cancel")}
          </button>
          <button
            type="button"
            className="button button-primary"
            data-autofocus
            onClick={() => unsaved.answer("save")}
          >
            {t("unsaved.save")}
          </button>
        </>
      }
    >
      {t("unsaved.body")}
    </Modal>
  );
}
