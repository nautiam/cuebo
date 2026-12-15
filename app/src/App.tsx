import { useState } from "react";
import { useTranslation } from "react-i18next";
import "./App.css";
import { ErrorBanner } from "./panels/ErrorBanner";
import { ProjectMenu } from "./panels/ProjectMenu";
import { RelinkDialog } from "./panels/RelinkDialog";
import { StartScreen } from "./panels/StartScreen";
import { TrackDetails } from "./panels/TrackDetails";
import { TrackDialog } from "./panels/TrackDialog";
import { TrackList } from "./panels/TrackList";
import { UnsavedDialog } from "./panels/UnsavedDialog";
import { useSession } from "./project/session";
import { type Services, ServicesProvider } from "./services";
import { Timeline } from "./timeline/Timeline";

function Shell() {
  const { t } = useTranslation();
  const [position, setPosition] = useState(0);
  return (
    <div className="shell">
      <aside className="region region-tracks" data-testid="track-panel">
        <header className="panel-header">
          <h2 className="panel-title">{t("tracks.title")}</h2>
          <ProjectMenu />
        </header>
        <TrackList />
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
        <Timeline positionSamples={position} onSeek={setPosition} />
      </section>
      <section
        className="region region-lower"
        data-testid="lower-panel"
        aria-label={t("details.label")}
      >
        <TrackDetails />
      </section>
      <aside className="region region-side" data-testid="side-panel" aria-label={t("side.label")} />
      <section
        className="region region-transport"
        data-testid="transport-bar"
        aria-label={t("transport.label")}
      />
    </div>
  );
}

export function App({ services }: { services: Services }) {
  const screen = useSession((state) => state.screen);
  return (
    <ServicesProvider value={services}>
      {screen === "start" ? <StartScreen /> : <Shell />}
      <ErrorBanner />
      <TrackDialog />
      <RelinkDialog />
      <UnsavedDialog />
    </ServicesProvider>
  );
}
