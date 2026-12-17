import { Wrench } from "lucide-react";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Menu } from "../components/Menu";
import { useServices } from "../services";
import { useSettings } from "../settings/store";
import { openLogFolder, toggleNoteOverlay } from "../shortcuts/actions";
import { toggleLineUp, useLineUp } from "../timeline/lineUp";
import { AboutDialog } from "./AboutDialog";

/** The Tools menu. Its items change only what is shown, so Show Mode leaves them on. */
export function ToolsMenu() {
  const { t } = useTranslation();
  const { backend } = useServices();
  const notes = useSettings((state) => state.settings.video.notesOverlay);
  const lineUp = useLineUp((state) => state.on);
  const [about, setAbout] = useState(false);
  return (
    <>
      <Menu
        label={t("tools.menu")}
        icon={Wrench}
        items={[
          [t("tools.noteOverlay"), toggleNoteOverlay, false, notes.enabled],
          [t("lineUp.label"), toggleLineUp, false, lineUp],
          [t("tools.openLogFolder"), () => void openLogFolder(backend)],
          [t("about.menu"), () => setAbout(true)],
        ]}
      />
      {about ? <AboutDialog onClose={() => setAbout(false)} /> : null}
    </>
  );
}
