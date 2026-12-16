import { useTranslation } from "react-i18next";
import { Modal } from "../components/Modal";
import { useShowMode } from "../show/showMode";

export function ShowModeDialog() {
  const { t } = useTranslation();
  const asking = useShowMode((state) => state.asking);
  if (!asking) return null;
  const quit = asking.kind === "quit";
  return (
    <Modal
      title={t(quit ? "showMode.quitTitle" : "showMode.turnOffTitle")}
      onCancel={() => asking.answer(false)}
      actions={
        <>
          <span className="spacer" />
          <button
            type="button"
            className="button button-primary"
            data-autofocus
            onClick={() => asking.answer(false)}
          >
            {t("showMode.cancel")}
          </button>
          <button type="button" className="button" onClick={() => asking.answer(true)}>
            {t(quit ? "showMode.quit" : "showMode.turnOff")}
          </button>
        </>
      }
    >
      {t(quit ? "showMode.quitBody" : "showMode.turnOffBody")}
    </Modal>
  );
}
