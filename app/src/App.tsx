import { type CSSProperties, useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import "./App.css";
import { beginEdit } from "./cues/session";
import { useOscCommands } from "./osc/commands";
import { useOscSync } from "./osc/sync";
import { ChangedDialog } from "./panels/ChangedDialog";
import { CueList } from "./panels/CueList";
import { CueTypeBar } from "./panels/CueTypeBar";
import { CueTypesDialog } from "./panels/CueTypesDialog";
import { ErrorBanner } from "./panels/ErrorBanner";
import { ExportDialog } from "./panels/ExportDialog";
import { GoToCueDialog } from "./panels/GoToCueDialog";
import { ImportDialog } from "./panels/ImportDialog";
import { LowerPanel, PanelDivider, shareStyle } from "./panels/LowerPanel";
import { LtcAskDialog } from "./panels/LtcAskDialog";
import { LtcDialog } from "./panels/LtcDialog";
import { ProjectMenu } from "./panels/ProjectMenu";
import { RelinkDialog } from "./panels/RelinkDialog";
import { SettingsDialog } from "./panels/SettingsDialog";
import { ShowModeDialog } from "./panels/ShowModeDialog";
import { SideDivider } from "./panels/SideDivider";
import { StartScreen } from "./panels/StartScreen";
import { LoadTemplateDialog, SaveTemplateDialog } from "./panels/TemplateDialogs";
import { TimecodeClock } from "./panels/TimecodeClock";
import { ToolsMenu } from "./panels/ToolsMenu";
import { TrackDialog } from "./panels/TrackDialog";
import { TrackList } from "./panels/TrackList";
import { TransportBar } from "./panels/TransportBar";
import { UnsavedDialog } from "./panels/UnsavedDialog";
import { WindowMenu } from "./panels/WindowMenu";
import { useSession } from "./project/session";
import { type Services, ServicesProvider, useServices } from "./services";
import { useSettings } from "./settings/store";
import { useShortcuts } from "./shortcuts/useShortcuts";
import { Timeline } from "./timeline/Timeline";
import { useEngineTracks, useSlotMix } from "./transport/engineTracks";
import { useTransportState, useTransportSync } from "./transport/hooks";
import { useVideoWindowFeed } from "./video/feed";
import { useVideoServing } from "./video/sources";
import { getVideoWindowControl } from "./video/windowBridge";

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
  const { t, i18n } = useTranslation();
  const { backend, transport } = useServices();
  useTransportSync();
  useVideoWindowFeed(getVideoWindowControl(), backend, transport, i18n.language);
  useOscSync();
  useOscCommands();
  useVideoServing();
  const share = useSettings((state) => state.settings.layout.timelineShare);
  const sideWidth = useSettings((state) => state.settings.layout.sideWidth);
  const shell = useRef<HTMLDivElement>(null);
  useEffect(() => {
    // The start screen took the focused button with it; a dialog opened at once keeps its own.
    if (document.activeElement !== document.body) return;
    shell.current?.querySelector<HTMLElement>("[data-first-focus]:not(:disabled)")?.focus();
  }, []);
  return (
    <div
      ref={shell}
      className="shell"
      style={{ ...shareStyle(share), "--side-width": `${sideWidth}px` } as CSSProperties}
    >
      <aside className="region region-tracks" data-testid="track-panel">
        <header className="panel-header">
          <h2 className="panel-title">{t("tracks.title")}</h2>
          <div className="panel-menus">
            <ProjectMenu />
            <ToolsMenu />
            <WindowMenu />
          </div>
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
        <PanelDivider />
        <LowerPanel />
      </section>
      <aside className="region region-side" data-testid="side-panel" aria-label={t("side.label")}>
        <SideDivider />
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
  useEngineTracks();
  useSlotMix();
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
      <ImportDialog />
      <ExportDialog />
      <SaveTemplateDialog />
      <LoadTemplateDialog />
      <SettingsDialog />
      <LtcAskDialog />
      <LtcDialog />
      <UnsavedDialog />
      <ChangedDialog />
      <ShowModeDialog />
    </ServicesProvider>
  );
}
