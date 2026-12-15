import { useTranslation } from "react-i18next";
import "./App.css";
import { beginEdit } from "./cues/session";
import { CueList } from "./panels/CueList";
import { CueTypeBar } from "./panels/CueTypeBar";
import { CueTypesDialog } from "./panels/CueTypesDialog";
import { ErrorBanner } from "./panels/ErrorBanner";
import { GoToCueDialog } from "./panels/GoToCueDialog";
import { ProjectMenu } from "./panels/ProjectMenu";
import { RelinkDialog } from "./panels/RelinkDialog";
import { SettingsDialog } from "./panels/SettingsDialog";
import { StartScreen } from "./panels/StartScreen";
import { TimecodeClock } from "./panels/TimecodeClock";
import { TrackDetails } from "./panels/TrackDetails";
import { TrackDialog } from "./panels/TrackDialog";
import { TrackList } from "./panels/TrackList";
import { TransportBar } from "./panels/TransportBar";
import { UnsavedDialog } from "./panels/UnsavedDialog";
import { useSession } from "./project/session";
import { type Services, ServicesProvider, useServices } from "./services";
import { useShortcuts } from "./shortcuts/useShortcuts";
import { Timeline } from "./timeline/Timeline";
import { useTransportState, useTransportSync } from "./transport/hooks";

// Only this part re-renders as the playhead moves.
function PlayingTimeline() {
  const { transport } = useServices();
  const { positionSamples, status } = useTransportState();
  return (
    <Timeline
      positionSamples={positionSamples}
      onSeek={(sample) => transport.seek(sample)}
      onEditCue={(cueId) => beginEdit(cueId, "label", { transport })}
      playing={status === "playing"}
    />
  );
}

function Shell() {
  const { t } = useTranslation();
  useTransportSync();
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
      >
        <CueTypeBar />
      </div>
      <section
        className="region region-timeline"
        data-testid="timeline"
        aria-label={t("timeline.label")}
      >
        <PlayingTimeline />
      </section>
      <section
        className="region region-lower"
        data-testid="lower-panel"
        aria-label={t("details.label")}
      >
        <TrackDetails />
      </section>
      <aside className="region region-side" data-testid="side-panel" aria-label={t("side.label")}>
        <TimecodeClock />
        <CueList />
      </aside>
      <section
        className="region region-transport"
        data-testid="transport-bar"
        aria-label={t("transport.label")}
      >
        <TransportBar />
      </section>
    </div>
  );
}

function Screens() {
  const screen = useSession((state) => state.screen);
  useShortcuts();
  return screen === "start" ? <StartScreen /> : <Shell />;
}

export function App({ services }: { services: Services }) {
  return (
    <ServicesProvider value={services}>
      <Screens />
      <ErrorBanner />
      <TrackDialog />
      <RelinkDialog />
      <CueTypesDialog />
      <GoToCueDialog />
      <SettingsDialog />
      <UnsavedDialog />
    </ServicesProvider>
  );
}
