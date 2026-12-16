import { useTranslation } from "react-i18next";
import { Modal } from "../components/Modal";
import { addAskedFiles } from "../project/addFiles";
import { useUi } from "./ui";

/** One question for the whole set of files just added. Not having LTC is the default answer. */
export function LtcAskDialog() {
  const { t } = useTranslation();
  const asking = useUi((state) => state.ltcAsk);
  if (!asking) return null;
  const answer = (hasLtc: boolean) => addAskedFiles(asking.paths, hasLtc);
  return (
    <Modal
      title={t("ltcAsk.title")}
      onCancel={() => answer(false)}
      actions={
        <>
          <button type="button" className="button" onClick={() => answer(true)}>
            {t("ltcAsk.yes")}
          </button>
          <span className="spacer" />
          <button
            type="button"
            className="button button-primary"
            data-autofocus
            onClick={() => answer(false)}
          >
            {t("ltcAsk.no")}
          </button>
        </>
      }
    >
      {t("ltcAsk.body")}
    </Modal>
  );
}
