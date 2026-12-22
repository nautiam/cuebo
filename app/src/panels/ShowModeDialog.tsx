import { useTranslation } from "react-i18next";
import { Modal } from "../components/Modal";
import { useShowMode } from "../show/showMode";

export function ShowModeDialog() {
  const { t } = useTranslation();
  const asking = useShowMode((state) => state.asking);
  if (!asking) return null;
  const texts = {
    turnOff: ["showMode.turnOffTitle", "showMode.turnOffBody", "showMode.turnOff"],
    quit: ["showMode.quitTitle", "showMode.quitBody", "showMode.quit"],
    openFile: ["showMode.openFileTitle", "showMode.openFileBody", "showMode.openFile"],
    ltc: ["showMode.ltcTitle", "showMode.ltcBody", "showMode.ltcChange"],
    slotMusic: ["showMode.slotMusicTitle", "showMode.slotMusicBody", "showMode.ltcChange"],
    slotEnabled: ["showMode.slotMusicTitle", "showMode.slotEnabledBody", "showMode.ltcChange"],
    slotDevice: ["showMode.slotMusicTitle", "showMode.slotDeviceBody", "showMode.ltcChange"],
    slotDeviceOff: ["showMode.slotMusicTitle", "showMode.slotDeviceOffBody", "showMode.ltcChange"],
    slotDeviceOn: ["showMode.slotMusicTitle", "showMode.slotDeviceOnBody", "showMode.ltcChange"],
    slotChannel: ["showMode.slotMusicTitle", "showMode.slotChannelBody", "showMode.ltcChange"],
    slotDelay: ["showMode.slotMusicTitle", "showMode.slotDelayBody", "showMode.ltcChange"],
  }[asking.kind] as [string, string, string];
  const [title, body, confirm] = texts;
  return (
    <Modal
      title={t(title)}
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
            {t(confirm)}
          </button>
        </>
      }
    >
      {t(body)}
    </Modal>
  );
}
