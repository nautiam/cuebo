import { Wrench } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Menu } from "../components/Menu";
import { updateSection, useSettings } from "../settings/store";

/** The Tools menu. Its items change only what is shown, so Show Mode leaves them on. */
export function ToolsMenu() {
  const { t } = useTranslation();
  const notes = useSettings((state) => state.settings.video.notesOverlay);
  const toggleNotes = () => {
    const current = useSettings.getState().settings.video.notesOverlay;
    return updateSection("video", { notesOverlay: { ...current, enabled: !current.enabled } });
  };
  return (
    <Menu
      label={t("tools.menu")}
      icon={Wrench}
      items={[[t("tools.noteOverlay"), toggleNotes, false, notes.enabled]]}
    />
  );
}
