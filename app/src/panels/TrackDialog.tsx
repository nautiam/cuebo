import { useState } from "react";
import { useTranslation } from "react-i18next";
import type { EndOfTrack, FrameRate, ProjectDocument, Track, VideoSlot } from "../backend/port";
import { Modal } from "../components/Modal";
import { TRACK_COLORS } from "../document/defaults";
import { parsePreRoll } from "../document/model";
import { END_OF_TRACK } from "../document/nextTrack";
import { useDocument } from "../document/store";
import * as ops from "../document/tracks";
import { forgetPicked } from "../project/mediaCache";
import { useSession } from "../project/session";
import { useServices } from "../services";
import { useSettings } from "../settings/store";
import { editsLocked, useShowMode } from "../show/showMode";
import { rateOptionLabel } from "../timecode/labels";
import {
  FRAME_RATES,
  formatTimecode,
  frameNumberFromTimecode,
  parseTimecode,
  type Result,
  timecodeFromFrameNumber,
} from "../timecode/timecode";
import { trustSlotFile } from "../video/sources";
import "./tracks.css";
import { MediaSlotRow, parseVideoOffset, type SlotDraft, slotDraft } from "./MediaSlotRow";
import { SlotVolume } from "./SlotMixControls";
import { useUi } from "./ui";

const VIDEO_SLOTS: readonly VideoSlot[] = ["aux1", "aux2"];

function offsetFrames(text: string, rate: FrameRate): Result<number> {
  const parsed = parseTimecode(text, rate);
  return parsed.ok ? frameNumberFromTimecode(parsed.value, rate) : parsed;
}

function showOffset(frames: number, rate: FrameRate): string {
  return formatTimecode(timecodeFromFrameNumber(frames, rate));
}

export function TrackDialog() {
  const mode = useUi((state) => state.trackDialog);
  const track = useDocument((state) =>
    mode?.kind === "edit" ? state.document.tracks.find((t) => t.id === mode.trackId) : undefined,
  );
  if (!mode || (mode.kind === "edit" && !track)) return null;
  return <TrackForm key={track?.id ?? "new"} track={track} />;
}

function TrackForm({ track }: { track: Track | undefined }) {
  const { t } = useTranslation();
  const { backend } = useServices();
  const defaults = useSettings((state) => state.settings.trackDefaults);
  const trackCount = useDocument((state) => state.document.tracks.length);
  const index = useDocument((state) => state.document.tracks.findIndex((t) => t.id === track?.id));
  const cueCount = useDocument(
    (state) => state.document.cues.filter((cue) => cue.trackId === track?.id).length,
  );

  const [name, setName] = useState(track?.name ?? "");
  const [color, setColor] = useState<string>(
    track?.color ?? TRACK_COLORS[trackCount % TRACK_COLORS.length] ?? TRACK_COLORS[0],
  );
  const [mediaPath, setMediaPath] = useState(track?.media.main?.absolutePath ?? null);
  const [mediaPicked, setMediaPicked] = useState(false);
  const [frameRate, setFrameRate] = useState(track?.frameRate ?? defaults.frameRate);
  const [offsetText, setOffsetText] = useState(showOffset(track?.offsetFrames ?? 0, frameRate));
  const [preRollText, setPreRollText] = useState(
    String(track?.preRollSeconds ?? defaults.preRollSeconds),
  );
  const [endOfTrack, setEndOfTrack] = useState<EndOfTrack | null>(track?.endOfTrack ?? null);
  const settingsEnd = useSettings((state) => state.settings.tracks.endOfTrack ?? "stop");
  const [videos, setVideos] = useState<Record<VideoSlot, SlotDraft>>({
    aux1: slotDraft(track?.media.aux1 ?? null),
    aux2: slotDraft(track?.media.aux2 ?? null),
  });
  const [mainGainDb, setMainGainDb] = useState(track?.media.main?.gainDb ?? 0);
  const locked = useShowMode((state) => state.on);
  const [confirmingDelete, setConfirmingDelete] = useState(false);
  const [hasLtc, setHasLtc] = useState(false);

  const close = () => useUi.setState({ trackDialog: null });
  const offset = offsetFrames(offsetText, frameRate);
  const preRoll = parsePreRoll(preRollText);
  const fallbackName = mediaPath
    ? ops.trackNameFromPath(backend.fileName(mediaPath))
    : (track?.name ?? `Track ${trackCount + 1}`);

  const changeRate = (next: FrameRate) => {
    // The offset is a timecode the user chose: keep what it shows, not its frame count.
    if (offset.ok) setOffsetText(showOffset(ops.offsetAtRate(offset.value, frameRate, next), next));
    setFrameRate(next);
  };

  const chooseFile = async () => {
    const [picked] = await backend.pickMediaFiles();
    if (!picked) return;
    setMediaPath(picked);
    setMediaPicked(true);
  };

  const videosValid = VIDEO_SLOTS.every(
    (slot) => parseVideoOffset(videos[slot].offsetText) !== null,
  );
  const valid = offset.ok && preRoll !== null && videosValid;

  // Media 2 and 3 as the dialog holds them; a slot left as it was is not touched.
  const applyVideos = (document: ProjectDocument, id: string): ProjectDocument => {
    let next = document;
    for (const slot of VIDEO_SLOTS) {
      const draft = videos[slot];
      const old = next.tracks.find((one) => one.id === id)?.media[slot] ?? null;
      next = ops.setVideoSlot(next, id, slot, draft.path);
      if (draft.path === null) continue;
      const seconds = parseVideoOffset(draft.offsetText) ?? 0;
      if (seconds !== (old?.offsetSeconds ?? 0)) next = ops.setVideoOffset(next, id, slot, seconds);
      if (draft.hidden !== (old?.hidden ?? false)) {
        next = ops.setVideoHidden(next, id, slot, draft.hidden);
      }
      if (draft.gainDb !== (old?.gainDb ?? 0)) next = ops.setSlotGain(next, id, slot, draft.gainDb);
      if (draft.muted !== (old?.muted ?? false)) {
        next = ops.setSlotMuted(next, id, slot, draft.muted);
      }
    }
    const main = next.tracks.find((one) => one.id === id)?.media.main;
    if (main && main.gainDb !== mainGainDb) next = ops.setSlotGain(next, id, "main", mainGainDb);
    return next;
  };
  const trustVideos = (id: string) => {
    for (const slot of VIDEO_SLOTS) {
      const { path, picked } = videos[slot];
      if (path && picked) trustSlotFile(id, path);
    }
  };

  // Hands back the edited track's id, or null when a field holds a refused value.
  const apply = (): string | null => {
    if (!offset.ok || preRoll === null || !videosValid) return null;
    // The store refuses the edit in Show Mode; then no picked path may be trusted either.
    if (editsLocked()) return null;
    const timing = { frameRate, offsetFrames: offset.value, preRollSeconds: preRoll };
    const store = useDocument.getState();
    // Read as it is now, the same file picked again too.
    if (mediaPath && mediaPicked) forgetPicked(mediaPath);
    if (!track) {
      store.change((document) => {
        const added = ops.addTrack(
          document,
          { name, mediaPath, frameRate, preRollSeconds: preRoll },
          () => crypto.randomUUID(),
        );
        const id = added.tracks.at(-1)?.id ?? "";
        const timed = ops.setTrackTiming(ops.setTrackColor(added, id, color), id, timing);
        return applyVideos(ops.setTrackEndOfTrack(timed, id, endOfTrack), id);
      });
      const added = useDocument.getState().document.tracks.at(-1);
      if (!added) return null;
      trustVideos(added.id);
      useDocument.getState().selectTrack(added.id);
      return added.id;
    }

    const id = track.id;
    const newName = name.trim() || track.name;
    const mediaChanged = mediaPath !== (track.media.main?.absolutePath ?? null);
    const timingChanged =
      frameRate !== track.frameRate ||
      offset.value !== track.offsetFrames ||
      preRoll !== track.preRollSeconds;
    trustVideos(id);
    // Untouched fields are left alone so that Done without changes is not an edit.
    store.change((document) => {
      let next = document;
      if (newName !== track.name) next = ops.renameTrack(next, id, newName);
      if (color !== track.color) next = ops.setTrackColor(next, id, color);
      if (mediaChanged) next = ops.setTrackMedia(next, id, mediaPath);
      if (timingChanged) next = ops.setTrackTiming(next, id, timing);
      if (endOfTrack !== (track.endOfTrack ?? null)) {
        next = ops.setTrackEndOfTrack(next, id, endOfTrack);
      }
      return applyVideos(next, id);
    });
    if (mediaPicked && mediaPath) useSession.getState().trustPath(mediaPath);
    return id;
  };

  const submit = () => {
    const id = apply();
    if (!id) return;
    close();
    // Asked only for a new track with a file; the dialog opens after the one undo step.
    if (!track && mediaPath && hasLtc) useUi.setState({ ltcDialog: { trackIds: [id] } });
  };

  const editNext = (target: string | undefined) => {
    if (!target) return;
    useDocument.getState().selectTrack(target);
    useUi.setState({ trackDialog: { kind: "edit", trackId: target } });
  };

  const duplicate = () => {
    const id = apply();
    const store = useDocument.getState();
    const applied = store.document.tracks.find((t) => t.id === id);
    if (applied)
      editNext(store.duplicateTrack(applied.id, t("trackDialog.copyName", { name: applied.name })));
  };

  const step = (by: 1 | -1) => {
    if (!apply()) return;
    editNext(useDocument.getState().document.tracks[index + by]?.id);
  };

  if (track && confirmingDelete) {
    return (
      <Modal
        title={
          cueCount > 0
            ? t("trackDialog.deleteConfirm", { name: track.name, count: cueCount })
            : t("trackDialog.deleteConfirmNoCues", { name: track.name })
        }
        onCancel={() => setConfirmingDelete(false)}
        actions={
          <>
            <button type="button" className="button" onClick={() => setConfirmingDelete(false)}>
              {t("unsaved.cancel")}
            </button>
            <button
              type="button"
              className="button button-danger"
              data-autofocus
              onClick={() => {
                useDocument.getState().removeTrack(track.id);
                close();
              }}
            >
              {t("trackDialog.delete")}
            </button>
          </>
        }
      />
    );
  }

  return (
    <Modal
      title={track ? t("trackDialog.editTitle") : t("trackDialog.newTitle")}
      onCancel={close}
      actions={
        <>
          {track ? (
            <button
              type="button"
              className="button button-danger"
              onClick={() => setConfirmingDelete(true)}
            >
              {t("trackDialog.deleteTrack")}
            </button>
          ) : null}
          {track ? (
            <button type="button" className="button" disabled={!valid} onClick={duplicate}>
              {t("trackDialog.duplicate")}
            </button>
          ) : null}
          <span className="spacer" />
          <button type="button" className="button" onClick={close}>
            {t("unsaved.cancel")}
          </button>
          <button
            type="button"
            className="button button-primary"
            disabled={!valid}
            onClick={submit}
          >
            {track ? t("trackDialog.done") : t("trackDialog.add")}
          </button>
        </>
      }
    >
      {track ? (
        <div className="track-steps">
          <button
            type="button"
            className="button"
            disabled={!valid || index <= 0}
            onClick={() => step(-1)}
          >
            {t("trackDialog.previous")}
          </button>
          <button
            type="button"
            className="button"
            disabled={!valid || index >= trackCount - 1}
            onClick={() => step(1)}
          >
            {t("trackDialog.next")}
          </button>
        </div>
      ) : null}
      <label className="field">
        {t("trackDialog.name")}
        <input
          type="text"
          value={name}
          placeholder={fallbackName}
          data-autofocus
          onChange={(event) => setName(event.target.value)}
        />
      </label>

      <div className="field">
        {t("trackDialog.file")}
        <div className="file-row">
          <span title={mediaPath ?? undefined}>
            {mediaPath ? backend.fileName(mediaPath) : t("details.noFile")}
          </span>
          <button type="button" className="button" onClick={() => void chooseFile()}>
            {t("trackDialog.chooseFile")}
          </button>
        </div>
        {mediaPath ? (
          <div className="field-row slot-mix">
            <SlotVolume
              label={t("trackDialog.mainVolume")}
              value={mainGainDb}
              disabled={locked}
              onInput={setMainGainDb}
            />
          </div>
        ) : null}
      </div>

      {VIDEO_SLOTS.map((slot) => (
        <MediaSlotRow
          key={slot}
          slot={slot}
          trackId={track?.id ?? null}
          draft={videos[slot]}
          disabled={locked}
          onChange={(next) => setVideos((all) => ({ ...all, [slot]: next }))}
        />
      ))}

      <fieldset className="swatches">
        <legend>{t("trackDialog.colour")}</legend>
        {TRACK_COLORS.map((swatch, index) => (
          <label key={swatch} style={{ background: swatch }}>
            <input
              type="radio"
              name="track-colour"
              aria-label={`${t("trackDialog.colour")} ${index + 1}`}
              checked={color === swatch}
              onChange={() => setColor(swatch)}
            />
          </label>
        ))}
      </fieldset>

      <div className="field-row">
        <label className="field">
          {t("trackDialog.frameRate")}
          <select
            value={frameRate}
            onChange={(event) => changeRate(event.target.value as FrameRate)}
          >
            {FRAME_RATES.map((rate) => (
              <option key={rate} value={rate}>
                {rateOptionLabel(rate)}
              </option>
            ))}
          </select>
        </label>
        <label className="field">
          {t("trackDialog.offset")}
          <input
            type="text"
            className="tabular"
            value={offsetText}
            aria-invalid={!offset.ok}
            onChange={(event) => setOffsetText(event.target.value)}
          />
        </label>
        <label className="field">
          {t("trackDialog.preRoll")}
          <input
            type="text"
            inputMode="decimal"
            className="tabular"
            value={preRollText}
            aria-invalid={preRoll === null}
            onChange={(event) => setPreRollText(event.target.value)}
          />
        </label>
      </div>
      {offset.ok ? null : (
        <p className="field-error">{t(`trackDialog.offsetErrors.${offset.error}`)}</p>
      )}
      {preRoll === null ? <p className="field-error">{t("trackDialog.preRollError")}</p> : null}

      <label className="field">
        {t("endOfTrack.label")}
        <select
          value={endOfTrack ?? ""}
          onChange={(event) => setEndOfTrack((event.target.value || null) as EndOfTrack | null)}
        >
          <option value="">
            {t("endOfTrack.asSettings", { choice: t(`endOfTrack.${settingsEnd}`) })}
          </option>
          {END_OF_TRACK.map((choice) => (
            <option key={choice} value={choice}>
              {t(`endOfTrack.${choice}`)}
            </option>
          ))}
        </select>
      </label>

      {!track && mediaPath ? (
        <fieldset className="field">
          <legend>{t("trackDialog.ltcInFile")}</legend>
          <label>
            <input
              type="radio"
              name="new-track-ltc"
              checked={!hasLtc}
              onChange={() => setHasLtc(false)}
            />{" "}
            {t("ltcAsk.no")}
          </label>
          <label>
            <input
              type="radio"
              name="new-track-ltc"
              checked={hasLtc}
              onChange={() => setHasLtc(true)}
            />{" "}
            {t("ltcAsk.yes")}
          </label>
        </fieldset>
      ) : null}

      {track ? (
        <div className="field">
          {t("trackDialog.ltcInFile")}
          <span>
            {track.ltcChannels.length === 0
              ? t("trackDialog.ltcNone")
              : track.ltcChannels
                  .map((channel) => t("trackDialog.ltcChannel", { channel: channel + 1 }))
                  .join(", ")}
          </span>
          <div>
            <button
              type="button"
              className="button"
              // The track's fields are read again after the LTC dialog, so this one closes first.
              onClick={() =>
                useUi.setState({ trackDialog: null, ltcDialog: { trackIds: [track.id] } })
              }
            >
              {t("trackDialog.readLtc")}
            </button>
            {track.ltcChannels.length > 0 ? (
              <button
                type="button"
                className="button"
                onClick={() => useDocument.getState().setTrackLtcChannels(track.id, [])}
              >
                {t("trackDialog.useAsMusic")}
              </button>
            ) : null}
          </div>
        </div>
      ) : null}
    </Modal>
  );
}
