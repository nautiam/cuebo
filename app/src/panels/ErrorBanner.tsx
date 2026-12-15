import { useTranslation } from "react-i18next";
import "../components/ui.css";
import { useSession } from "../project/session";
import { useServices } from "../services";
import { useSettings } from "../settings/store";

const HEADINGS = {
  open: "errors.opening",
  save: "errors.saving",
  template: "errors.readingTemplate",
} as const;

export function ErrorBanner() {
  const { t } = useTranslation();
  const { lifecycle } = useServices();
  const notice = useSession((state) => state.notice);
  const recents = useSettings((state) => state.settings.recentProjects);
  if (!notice) return null;
  if (notice.kind === "skipped" || notice.kind === "info") {
    const text =
      notice.kind === "info"
        ? t(notice.key, notice.values ?? {})
        : t("tracks.skipped", { count: notice.count });
    return (
      <div className="banner banner-info" role="status">
        <div className="banner-text">{text}</div>
        <button type="button" className="button" onClick={lifecycle.dismissNotice}>
          {t("errors.dismiss")}
        </button>
      </div>
    );
  }
  const staleRecent =
    notice.kind === "open" && notice.error.code === "io" && recents.includes(notice.path)
      ? notice.path
      : null;
  return (
    <div className="banner" role="alert">
      <div className="banner-text">
        <strong>{t(HEADINGS[notice.kind], { name: notice.name })}</strong>
        {t(`errors.${notice.error.code}`)}
        <span className="banner-detail">{notice.error.message}</span>
      </div>
      {staleRecent ? (
        <button
          type="button"
          className="button"
          onClick={() => void lifecycle.removeRecent(staleRecent)}
        >
          {t("start.removeRecent")}
        </button>
      ) : null}
      <button type="button" className="button" onClick={lifecycle.dismissNotice}>
        {t("errors.dismiss")}
      </button>
    </div>
  );
}
