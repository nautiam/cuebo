import { Lock } from "lucide-react";
import type { CSSProperties } from "react";
import { useTranslation } from "react-i18next";
import { Menu } from "../components/Menu";
import { dropCue } from "../cues/drop";
import { clearSolo, exitSolo, toggleSolo, useCueSession } from "../cues/session";
import { shownTypes } from "../document/cueQueries";
import { useDocument } from "../document/store";
import { useServices } from "../services";
import { useSettings } from "../settings/store";
import { runAction } from "../shortcuts/actions";
import { type DropSlot, keyLabel, slotKey } from "../shortcuts/bindings";
import { useShowMode } from "../show/showMode";
import "./cues.css";
import { useUi } from "./ui";

const DROP_KEYS = 10;

export function CueTypeBar() {
  const { t } = useTranslation();
  const services = useServices();
  const { transport } = services;
  const doc = useDocument((state) => state.document);
  const trackId = useDocument((state) => state.selectedTrackId);
  const locked = useShowMode((state) => state.on);
  const perTrack = doc.cueTypeVisibility === "perTrack";
  const solo = useCueSession((state) => state.solo);
  const bindings = useSettings((state) => state.settings.shortcuts.bindings);
  const openDialog = (startNew: boolean) =>
    useUi.setState({ cueTypesOpen: true, cueTypesStartNew: startNew });

  return (
    <div className="cue-type-bar">
      <Menu
        label={t("cueTypes.menu")}
        items={[
          [t("cueTypes.newType"), () => openDialog(true), locked],
          [t("cueTypes.edit"), () => openDialog(false), locked],
          [
            t("cueTypes.perTrack"),
            () => runAction("togglePerTrackVisibility", services),
            locked,
            perTrack,
          ],
          [t("cueTypes.resetToUsed"), () => runAction("resetToUsedTypes", services), locked],
          [
            t("cueTypes.copyToAll"),
            () => runAction("copyTypeVisibilityToAllTracks", services),
            locked || !perTrack || trackId === null,
          ],
        ]}
      />
      {solo !== null ? (
        <button
          type="button"
          className="solo-exit"
          aria-label={t("cueTypes.leaveSolo")}
          title={t("cueTypes.leaveSoloHint")}
          onClick={(event) => (event.altKey ? clearSolo() : exitSolo())}
        >
          S
        </button>
      ) : null}
      <div className="cue-chips">
        {shownTypes(doc, trackId).map((type, index) => {
          const slot = index < DROP_KEYS ? (`dropCue${index + 1}` as DropSlot) : null;
          const bound = slot ? slotKey(bindings, slot) : null;
          const key = bound === null ? undefined : bound;
          const dimmed = solo !== null && !solo.includes(type.id);
          return (
            <button
              key={type.id}
              type="button"
              className="cue-chip"
              style={{ "--chip": type.color } as CSSProperties}
              data-type-id={type.id}
              data-dimmed={dimmed ? "true" : undefined}
              aria-label={type.name}
              aria-keyshortcuts={key}
              aria-pressed={solo === null ? undefined : !dimmed}
              aria-description={
                locked ? t("showMode.locked") : type.locked ? t("cueTypes.locked") : undefined
              }
              data-show-locked={locked ? "true" : undefined}
              onClick={(event) =>
                event.altKey ? toggleSolo(type.id) : dropCue(type.id, { transport })
              }
            >
              <span className="cue-chip-name">{type.name}</span>
              {type.locked ? <Lock size={11} aria-hidden className="cue-chip-lock" /> : null}
              {key ? <kbd className="cue-chip-key">{keyLabel(key)}</kbd> : null}
            </button>
          );
        })}
      </div>
    </div>
  );
}
