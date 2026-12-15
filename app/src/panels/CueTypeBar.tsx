import { Lock } from "lucide-react";
import type { CSSProperties } from "react";
import { useTranslation } from "react-i18next";
import { Menu } from "../components/Menu";
import { dropCue } from "../cues/drop";
import { clearSolo, exitSolo, toggleSolo, useCueSession } from "../cues/session";
import { shownTypes } from "../document/cueQueries";
import { useDocument } from "../document/store";
import { useServices } from "../services";
import "./cues.css";
import { useUi } from "./ui";

const DROP_KEYS = 10;

export function CueTypeBar() {
  const { t } = useTranslation();
  const { transport } = useServices();
  const doc = useDocument((state) => state.document);
  const solo = useCueSession((state) => state.solo);
  const openDialog = (startNew: boolean) =>
    useUi.setState({ cueTypesOpen: true, cueTypesStartNew: startNew });

  return (
    <div className="cue-type-bar">
      <Menu
        label={t("cueTypes.menu")}
        items={[
          [t("cueTypes.newType"), () => openDialog(true)],
          [t("cueTypes.edit"), () => openDialog(false)],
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
        {shownTypes(doc).map((type, index) => {
          const key = index < DROP_KEYS ? String((index + 1) % 10) : undefined;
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
              aria-description={type.locked ? t("cueTypes.locked") : undefined}
              onClick={(event) =>
                event.altKey ? toggleSolo(type.id) : dropCue(type.id, { transport })
              }
            >
              <span className="cue-chip-name">{type.name}</span>
              {type.locked ? <Lock size={11} aria-hidden className="cue-chip-lock" /> : null}
              {key ? <kbd className="cue-chip-key">{key}</kbd> : null}
            </button>
          );
        })}
      </div>
    </div>
  );
}
