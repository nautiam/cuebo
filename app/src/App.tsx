import { useTranslation } from "react-i18next";
import "./App.css";

export function App() {
  const { t } = useTranslation();
  return (
    <div className="shell">
      <aside className="region region-tracks" data-testid="track-panel">
        <h2 className="panel-title">{t("tracks.title")}</h2>
        <p className="hint">{t("tracks.empty")}</p>
      </aside>
      <div
        className="region region-cues"
        data-testid="cue-type-bar"
        role="toolbar"
        aria-label={t("cueTypes.label")}
      />
      <section
        className="region region-timeline"
        data-testid="timeline"
        aria-label={t("timeline.label")}
      >
        <div className="center-hint">{t("timeline.empty")}</div>
      </section>
      <section
        className="region region-lower"
        data-testid="lower-panel"
        aria-label={t("details.label")}
      />
      <aside className="region region-side" data-testid="side-panel" aria-label={t("side.label")} />
      <section
        className="region region-transport"
        data-testid="transport-bar"
        aria-label={t("transport.label")}
      />
    </div>
  );
}
