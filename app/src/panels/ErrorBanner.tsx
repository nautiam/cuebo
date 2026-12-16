import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { errorDetail } from "../backend/port";
import "../components/ui.css";
import { type Notice, useSession } from "../project/session";
import { useServices } from "../services";
import { useSettings } from "../settings/store";

// Long enough to read a count of left-out cues; errors stay until dismissed.
const INFO_SECONDS = 8;

const HEADINGS = {
  open: "errors.opening",
  save: "errors.saving",
  template: "errors.readingTemplate",
} as const;

function NoticeBanner({ notice }: { notice: Notice }) {
  const { t } = useTranslation();
  const { lifecycle } = useServices();
  const recents = useSettings((state) => state.settings.recentProjects);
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
        {errorDetail(notice.error) ? (
          <span className="banner-detail">{errorDetail(notice.error)}</span>
        ) : null}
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

function BackupBanner() {
  const { t } = useTranslation();
  const problem = useSession((state) => state.backupProblem);
  if (!problem) return null;
  return (
    <div className="banner" role="alert">
      <div className="banner-text">
        <strong>{t("errors.backingUp")}</strong>
        {t(`errors.${problem.code}`)}
        {errorDetail(problem) ? (
          <span className="banner-detail">{errorDetail(problem)}</span>
        ) : null}
      </div>
      <button
        type="button"
        className="button"
        onClick={() => useSession.setState({ backupProblem: null })}
      >
        {t("errors.dismiss")}
      </button>
    </div>
  );
}

/** What went wrong or what happened, one line each; a backup problem never hides another one. */
export function ErrorBanner() {
  const notice = useSession((state) => state.notice);
  const problem = useSession((state) => state.backupProblem);
  useEffect(() => {
    if (notice?.kind !== "info" && notice?.kind !== "skipped") return;
    const timer = setTimeout(() => {
      if (useSession.getState().notice === notice) useSession.setState({ notice: null });
    }, INFO_SECONDS * 1000);
    return () => clearTimeout(timer);
  }, [notice]);
  if (!notice && !problem) return null;
  return (
    <div className="banners">
      {notice ? <NoticeBanner notice={notice} /> : null}
      <BackupBanner />
    </div>
  );
}
