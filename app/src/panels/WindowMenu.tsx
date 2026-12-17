import { AppWindow } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Menu } from "../components/Menu";
import { toggleVideoWindow, useVideoWindow } from "../video/feed";
import { getVideoWindowControl } from "../video/windowBridge";

/** The Window menu. Opening the video window changes nothing, so Show Mode leaves it on. */
export function WindowMenu() {
  const { t } = useTranslation();
  const open = useVideoWindow((state) => state.open);
  const control = getVideoWindowControl();
  return (
    <Menu
      label={t("window.menu")}
      icon={AppWindow}
      items={[[t("window.video"), () => toggleVideoWindow(control), control === null, open]]}
    />
  );
}
