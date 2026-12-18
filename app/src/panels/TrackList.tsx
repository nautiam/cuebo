import { Plus, TriangleAlert } from "lucide-react";
import {
  type KeyboardEvent,
  memo,
  type PointerEvent,
  useCallback,
  useEffect,
  useId,
  useRef,
  useState,
} from "react";
import { useTranslation } from "react-i18next";
import type { Track } from "../backend/port";
import "../components/ui.css";
import { useDocument } from "../document/store";
import { useTrackMedia } from "../project/mediaCache";
import { useSettings } from "../settings/store";
import { useShowMode } from "../show/showMode";
import "./tracks.css";
import { useMissingVideos } from "./RelinkDialog";
import { useUi } from "./ui";

// Must match `.track-row` in tracks.css: drag distance is turned into rows with it.
const ROW_HEIGHT = 28;

function clamp(value: number, low: number, high: number): number {
  return Math.max(low, Math.min(high, value));
}

interface RowProps {
  id: string;
  track: Track;
  index: number;
  selected: boolean;
  dropTarget: boolean;
  onDragStart: (index: number, event: PointerEvent) => void;
}

// A project can hold dozens of tracks: picking one draws again only the two rows it changes.
const TrackRow = memo(function TrackRow(props: RowProps) {
  const { id, track, index, selected, dropTarget, onDragStart } = props;
  const { t } = useTranslation();
  const media = useTrackMedia(track.id);
  const missingVideos = useMissingVideos(track).length > 0;
  const numbering = useSettings((state) => state.settings.tracks.numbering);
  const locked = useShowMode((state) => state.on);
  const [renaming, setRenaming] = useState(false);
  const row = useRef<HTMLDivElement>(null);
  const cancelled = useRef(false);

  useEffect(() => {
    if (selected) row.current?.scrollIntoView?.({ block: "nearest" });
  }, [selected]);

  const commit = (value: string) => {
    setRenaming(false);
    const name = value.trim();
    if (!cancelled.current && name && name !== track.name) {
      useDocument.getState().renameTrack(track.id, name);
    }
  };

  return (
    <div
      ref={row}
      id={id}
      role="option"
      aria-selected={selected}
      aria-label={numbering === "numberOnly" ? track.name : undefined}
      title={numbering === "numberOnly" ? track.name : undefined}
      data-numbering={numbering}
      tabIndex={-1}
      className={dropTarget ? "track-row track-row-drop" : "track-row"}
      onPointerDown={(event) => {
        if (!renaming && event.button === 0) onDragStart(index, event);
      }}
      onDoubleClick={() => {
        if (locked) return;
        cancelled.current = false;
        setRenaming(true);
      }}
    >
      {numbering === "nameOnly" ? null : <span className="track-number tabular">{index + 1}</span>}
      <span className="track-swatch" style={{ background: track.color }} />
      {renaming ? (
        <input
          className="track-rename"
          aria-label={t("tracks.nameLabel")}
          defaultValue={track.name}
          // biome-ignore lint/a11y/noAutofocus: the field appears because the user asked to rename
          autoFocus
          onFocus={(event) => event.currentTarget.select()}
          onPointerDown={(event) => event.stopPropagation()}
          onBlur={(event) => commit(event.currentTarget.value)}
          onKeyDown={(event) => {
            event.stopPropagation();
            if (event.key === "Escape") cancelled.current = true;
            if (event.key === "Enter" || event.key === "Escape") event.currentTarget.blur();
          }}
        />
      ) : numbering === "numberOnly" ? null : (
        <span className="track-name" title={track.name}>
          {track.name}
        </span>
      )}
      {media.status === "missing" || missingVideos ? (
        <button
          type="button"
          className="icon-button track-warning"
          aria-label={
            missingVideos
              ? t("tracks.locateFiles", { name: track.name })
              : t("tracks.locate", { name: track.name })
          }
          disabled={locked}
          onPointerDown={(event) => event.stopPropagation()}
          onClick={() => useUi.setState({ relinkTrackId: track.id })}
        >
          <TriangleAlert size={14} aria-hidden />
        </button>
      ) : null}
    </div>
  );
});

export function TrackList() {
  const { t } = useTranslation();
  const tracks = useDocument((state) => state.document.tracks);
  const selectedId = useDocument((state) => state.selectedTrackId);
  const locked = useShowMode((state) => state.on);
  const [dropIndex, setDropIndex] = useState<number | null>(null);
  const optionId = `${useId()}-track`;

  const latest = useRef({ tracks, locked });
  latest.current = { tracks, locked };

  const startDrag = useCallback((from: number, event: PointerEvent) => {
    const { tracks, locked } = latest.current;
    const track = tracks[from];
    if (!track) return;
    useDocument.getState().selectTrack(track.id);
    if (locked) return;
    const startY = event.clientY;
    let to = from;
    const move = (moved: globalThis.PointerEvent) => {
      to = clamp(from + Math.round((moved.clientY - startY) / ROW_HEIGHT), 0, tracks.length - 1);
      setDropIndex(to === from ? null : to);
    };
    const finish = (ended: Event) => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", finish);
      window.removeEventListener("pointercancel", finish);
      setDropIndex(null);
      if (ended.type === "pointerup" && to !== from) {
        useDocument.getState().moveTrack(track.id, to);
      }
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", finish);
    window.addEventListener("pointercancel", finish);
  }, []);

  const onKeyDown = (event: KeyboardEvent) => {
    const current = tracks.findIndex((track) => track.id === selectedId);
    const target =
      event.key === "ArrowDown"
        ? current + 1
        : event.key === "ArrowUp"
          ? current - 1
          : event.key === "Home"
            ? 0
            : event.key === "End"
              ? tracks.length - 1
              : null;
    if (target === null) return;
    event.preventDefault();
    event.stopPropagation();
    const next = tracks[clamp(target, 0, tracks.length - 1)];
    if (next) useDocument.getState().selectTrack(next.id);
  };

  return (
    <>
      {tracks.length === 0 ? (
        <p className="hint track-empty">{t("tracks.empty")}</p>
      ) : (
        <div
          className="track-list"
          role="listbox"
          aria-label={t("tracks.title")}
          // Focus stays on the list: this is how a screen reader hears the track the arrows reach.
          aria-activedescendant={selectedId ? `${optionId}-${selectedId}` : undefined}
          tabIndex={0}
          onKeyDown={onKeyDown}
        >
          {tracks.map((track, index) => (
            <TrackRow
              key={track.id}
              id={`${optionId}-${track.id}`}
              track={track}
              index={index}
              selected={track.id === selectedId}
              dropTarget={index === dropIndex}
              onDragStart={startDrag}
            />
          ))}
        </div>
      )}
      <footer className="track-footer">
        <button
          type="button"
          className="button"
          data-first-focus
          disabled={locked}
          onClick={() => useUi.setState({ trackDialog: { kind: "new" } })}
        >
          <Plus size={14} aria-hidden />
          {t("tracks.new")}
        </button>
        <button
          type="button"
          className="button"
          disabled={!selectedId || locked}
          onClick={() => {
            if (selectedId) useUi.setState({ trackDialog: { kind: "edit", trackId: selectedId } });
          }}
        >
          {t("tracks.edit")}
        </button>
      </footer>
    </>
  );
}
