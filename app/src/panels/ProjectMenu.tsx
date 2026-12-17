import { useState } from "react";
import { useTranslation } from "react-i18next";
import type { AudioExportLayout, EngineTrack, Track } from "../backend/port";
import { Menu } from "../components/Menu";
import { useDocument } from "../document/store";
import { useServices } from "../services";
import { requestExport, requestImport, runAction } from "../shortcuts/actions";
import { useShowMode } from "../show/showMode";
import { useTrackTiming } from "../transport/hooks";
import { AudioExportDialog } from "./AudioExportDialog";
import { useUi } from "./ui";

export function ProjectMenu() {
  const { t } = useTranslation();
  const services = useServices();
  const { lifecycle } = services;
  const locked = useShowMode((state) => state.on);
  const noTracks = useDocument((state) => state.document.tracks.length === 0);
  const track = useDocument((state) =>
    state.document.tracks.find((candidate) => candidate.id === state.selectedTrackId),
  );
  const { timing } = useTrackTiming(track);
  // Kept from the click: the selection can change under a running export, and it must not end it.
  const [exporting, setExporting] = useState<{
    layout: AudioExportLayout;
    track: Track;
    engineTrack: EngineTrack;
  } | null>(null);
  const playable = timing !== null && timing.mediaPath !== null && timing.frames > 0;
  const exportItem = (layout: AudioExportLayout): [string, () => void, boolean] => [
    t(`audioExport.${layout}`),
    () => {
      if (track && timing) setExporting({ layout, track, engineTrack: { ...timing } });
    },
    !playable,
  ];
  return (
    <>
      <Menu
        label={t("project.menu")}
        items={[
          [t("project.new"), () => lifecycle.newProject()],
          [t("project.open"), () => lifecycle.openProject()],
          [t("project.save"), lifecycle.save],
          [t("project.saveAs"), lifecycle.saveAs],
          [t("tracks.editAll"), () => runAction("editAllTracks", services), locked || noTracks],
          [t("import.menu"), requestImport, locked],
          [t("export.menu"), requestExport],
          [t("templates.save"), () => useUi.setState({ saveTemplateOpen: true })],
          [t("templates.load"), () => useUi.setState({ loadTemplateOpen: true }), locked],
          exportItem("ltcOnly"),
          exportItem("ltcLeft"),
          exportItem("ltcRight"),
          ...(playable
            ? []
            : [[t("audioExport.needsMusic"), () => {}, true] as [string, () => void, boolean]]),
          [t("project.close"), lifecycle.closeToStart],
        ]}
      />
      {exporting ? (
        <AudioExportDialog
          layout={exporting.layout}
          track={exporting.track}
          engineTrack={exporting.engineTrack}
          onClose={() => setExporting(null)}
        />
      ) : null}
    </>
  );
}
