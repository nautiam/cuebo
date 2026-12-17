import { AppWindow } from "lucide-react";
import { useTranslation } from "react-i18next";
import { toggleVideoWindow, useVideoWindow } from "./feed";
import { getVideoWindowControl } from "./windowBridge";
import "./videoWindow.css";

export function VideoWindowButton() {
  const { t } = useTranslation();
  const open = useVideoWindow((state) => state.open);
  const control = getVideoWindowControl();
  if (!control) return null;
  const label = open ? t("window.closeVideo") : t("window.openVideo");
  return (
    <button
      type="button"
      className="icon-button video-window-button"
      aria-label={label}
      title={label}
      aria-pressed={open}
      onClick={() => void toggleVideoWindow(control)}
    >
      <AppWindow size={16} aria-hidden />
    </button>
  );
}
