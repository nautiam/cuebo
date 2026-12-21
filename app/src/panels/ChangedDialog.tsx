import { useTranslation } from "react-i18next";
import { Modal } from "../components/Modal";
import { useSession } from "../project/session";

export function ChangedDialog() {
  const { t } = useTranslation();
  const changed = useSession((state) => state.changed);
  if (!changed) return null;
  return (
    <Modal
      title={t("changed.title", { name: changed.name })}
      onCancel={() => changed.answer("cancel")}
      actions={
        <>
          <button type="button" className="button" onClick={() => changed.answer("overwrite")}>
            {t("changed.overwrite")}
          </button>
          <span className="spacer" />
          <button type="button" className="button" onClick={() => changed.answer("cancel")}>
            {t("changed.cancel")}
          </button>
          <button
            type="button"
            className="button button-primary"
            data-autofocus
            onClick={() => changed.answer("saveAs")}
          >
            {t("changed.saveAs")}
          </button>
        </>
      }
    >
      {t("errors.changed")}
    </Modal>
  );
}
