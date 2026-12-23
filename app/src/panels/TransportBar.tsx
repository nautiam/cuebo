import {
  Link2Off,
  Lock,
  Pause,
  Play,
  Radio,
  RadioOff,
  Repeat,
  RotateCcw,
  Settings,
  SkipBack,
  SkipForward,
  Volume2,
  VolumeX,
} from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { EngineLevels, EngineStatus } from "../backend/port";
import { useDocument } from "../document/store";
import { MeterStrip } from "../meters/MeterStrip";
import { useServices } from "../services";
import { updateSection, updateSettings, useSettings } from "../settings/store";
import { runAction } from "../shortcuts/actions";
import { setShowMode, useShowMode } from "../show/showMode";
import { formatDuration } from "../timecode/labels";
import { nearestFrameSample } from "../timecode/timecode";
import { deviceGoneKey } from "../transport/deviceGone";
import { useEngineStatus } from "../transport/engineStatus";
import { useSelectedTrackTiming, useTransportState } from "../transport/hooks";
import { loopPlays, useLoops } from "../transport/loop";
import type { TransportState } from "../transport/port";
import {
  currentVolumeDb,
  formatVolumeDb,
  SILENT_DB,
  saveVolume,
  stageVolume,
  useLiveVolume,
} from "../transport/volume";
import {
  carriesMusic,
  defaultRouting,
  goneWithLtc,
  MAX_CHANNELS,
  musicRouteName,
  routingFor,
  slotRoutingFor,
} from "./AudioSettings";
import { mediaProblemText } from "./mediaProblemText";
import { useTimecodeInProblem } from "./timecodeInText";
import "./transport.css";
import { useUi } from "./ui";

export function TransportBar() {
  const { t } = useTranslation();
  const services = useServices();
  const { transport } = services;
  const { status, positionSamples, engine, driver, trackId } = useTransportState();
  const timing = useSelectedTrackTiming();
  const track = useDocument((state) => state.document.tracks.find((t) => t.id === timing?.id));
  const returnToStart = useSettings((state) => state.settings.returnToStartOnStop);
  const showMode = useShowMode((state) => state.on);
  const looping = useLoops((state) => (trackId ? loopPlays(state, trackId) : false));
  const preparing = usePreparing(trackId);
  const preparingNext = usePreparing(trackId, true);

  const first = timing ? -timing.preRollSamples : 0;
  const last = timing?.frames ?? 0;
  const position = Math.min(Math.max(positionSamples, first), last);
  const sampleRate = timing?.sampleRate ?? 1;
  const playing = status === "playing" || status === "starting";
  const chasing = driver === "chase";
  const playLabel = chasing
    ? t("timecodeIn.stopChasing")
    : playing
      ? t("transport.pause")
      : t("transport.play");
  // Read on pointerdown: the blur of a label cell that follows may already restart the music.
  const pausePressed = useRef<boolean | null>(null);

  return (
    <>
      <button
        type="button"
        className="icon-button"
        aria-label={t("transport.settings")}
        title={t("transport.settings")}
        onClick={() => useUi.setState({ settingsOpen: true })}
      >
        <Settings size={16} aria-hidden="true" />
      </button>

      <div className="transport-buttons">
        <button
          type="button"
          className="icon-button"
          aria-label={t("transport.toStart")}
          title={t("transport.toStart")}
          disabled={!timing}
          onClick={() => runAction("toTrackStart", services)}
        >
          <SkipBack size={16} aria-hidden="true" />
        </button>
        <button
          type="button"
          className="icon-button"
          aria-label={t("transport.toEnd")}
          title={t("transport.toEnd")}
          disabled={last === 0}
          onClick={() => runAction("toTrackEnd", services)}
        >
          <SkipForward size={16} aria-hidden="true" />
        </button>
        <button
          type="button"
          className="transport-play"
          aria-label={playLabel}
          title={chasing ? playLabel : (preparing ?? undefined)}
          // Stopping a chase is never refused for want of audio: the engine is moving the playhead.
          disabled={(last === 0 || (preparing !== null && !playing)) && !chasing}
          onPointerDown={() => {
            pausePressed.current = playing;
          }}
          onClick={(event) => {
            // A key press has no pointerdown before it (detail 0), so a stale value is skipped.
            const pause = event.detail > 0 ? (pausePressed.current ?? playing) : playing;
            pausePressed.current = null;
            if (chasing) transport.stopChasing();
            else if (pause) transport.pause();
            else transport.play();
          }}
        >
          {chasing ? (
            <Link2Off size={18} aria-hidden="true" />
          ) : playing ? (
            <Pause size={18} aria-hidden="true" />
          ) : (
            <Play size={18} aria-hidden="true" />
          )}
        </button>
        <button
          type="button"
          className="icon-button"
          aria-label={t("transport.returnToStart")}
          title={t("transport.returnToStart")}
          aria-pressed={returnToStart}
          onClick={() => void updateSettings({ returnToStartOnStop: !returnToStart })}
        >
          <RotateCcw size={16} aria-hidden="true" />
        </button>
        <button
          type="button"
          className="icon-button"
          aria-label={t("transport.loop")}
          title={t(chasing ? "transport.loopChasing" : "transport.loop")}
          aria-pressed={looping}
          disabled={!trackId || last === 0 || showMode || chasing}
          onClick={() => runAction("toggleLoop", services)}
        >
          <Repeat size={16} aria-hidden="true" />
        </button>
        <button
          type="button"
          className="icon-button show-mode-button"
          aria-label={t("transport.showMode")}
          title={t(showMode ? "transport.showModeOn" : "transport.showModeOff")}
          aria-pressed={showMode}
          onClick={() => void setShowMode(!showMode)}
        >
          <Lock size={16} aria-hidden="true" />
        </button>
      </div>

      <div className="transport-progress">
        <span className="tabular" data-testid="elapsed">
          {formatDuration(Math.floor(position / sampleRate))}
        </span>
        <div className="transport-track">
          <span className="transport-name">{track?.name}</span>
          <input
            type="range"
            aria-label={t("transport.position")}
            data-transport-keys
            min={first}
            max={last}
            step={1}
            value={position}
            disabled={first === last}
            onChange={(event) => {
              if (!track) return;
              const sample = Number(event.target.value);
              transport.seek(nearestFrameSample(sample, sampleRate, track.frameRate));
            }}
          />
        </div>
        <span className="tabular" data-testid="remaining">
          {formatDuration(Math.ceil((last - position) / sampleRate))}
        </span>
      </div>

      {showMode ? (
        <span className="show-mode-label" data-testid="show-mode-label">
          {t("showMode.title")}
        </span>
      ) : null}
      {chasing ? (
        <span className="chasing-label" data-testid="chasing-label">
          {t("timecodeIn.chasing")}
        </span>
      ) : null}
      <Levels />
      <MusicMeter />
      <EngineNotice engine={engine} status={status} />
      <BesideNotice engine={engine} field="mediaProblem" />
      <BesideNotice engine={engine} field="cacheProblem" />
      {preparing ? (
        <span className="transport-notice" data-testid="preparing-notice" title={preparing}>
          {preparing}
        </span>
      ) : null}
      {preparingNext ? (
        <span
          className="transport-notice"
          data-testid="next-preparing-notice"
          title={preparingNext}
        >
          {preparingNext}
        </span>
      ) : null}
      <UnderrunNotice />
      <LtcSlotNotice />
      <OutputNotice />
      <TimecodeInNotice />
    </>
  );
}

/** Slot 1, one thin bar per channel; its own component, so the playhead does not draw it. */
function MusicMeter() {
  const device = useEngineStatus((state) => state.status?.device ?? null);
  const slot = useEngineStatus((state) => state.status?.musicSlot);
  const routes = useSettings((state) => state.settings.audioOutput.routes);
  const routing = useMemo(
    () => (device ? routingFor(routes, device, musicRouteName(device, slot)) : defaultRouting(2)),
    [device, slot, routes],
  );
  return <MeterStrip slot={1} routing={routing} compact />;
}

// The engine prepares only the loaded track and the next one, so another id is the next one.
function usePreparing(trackId: string | null, ofNext = false): string | null {
  const { t } = useTranslation();
  const progress = useEngineStatus((state) => {
    const preparing = state.status?.preparing;
    if (!preparing || (preparing.trackId === trackId) === ofNext) return null;
    return preparing.progress;
  });
  if (progress === null) return null;
  const percent = Math.min(100, Math.max(0, Math.floor(progress * 100)));
  return t(ofNext ? "transport.preparingNext" : "transport.preparing", { percent });
}

const UNDERRUN_NOTICE_MS = 5000;

// Quiet, with no alert role: it says what happened, and the show goes on.
function UnderrunNotice() {
  const { t } = useTranslation();
  const [shown, setShown] = useState(false);
  useEffect(() => {
    // The count runs from when the device opened; only a rise the page sees is news.
    let last = useEngineStatus.getState().status?.underruns ?? null;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const stop = useEngineStatus.subscribe(({ status }) => {
      // A new engine starts a new count: its first word is not news either.
      if (!status) last = null;
      const count = status?.underruns;
      if (count === undefined) return;
      const grew = last !== null && count > last;
      last = count;
      if (!grew) return;
      setShown(true);
      clearTimeout(timer);
      timer = setTimeout(() => setShown(false), UNDERRUN_NOTICE_MS);
    });
    return () => {
      stop();
      clearTimeout(timer);
    };
  }, []);
  if (!shown) return null;
  return (
    <span
      className="transport-notice"
      data-testid="underrun-notice"
      title={t("transport.underrun")}
    >
      {t("transport.underrun")}
    </span>
  );
}

const NOTICES = {
  noDevice: "transport.noDevice",
  deviceOpen: "transport.deviceOpen",
  media: "transport.media",
  cache: "transport.cache",
} as const;

// Connecting is still silent: slot 1 is told as gone until it runs.
const slot1Away = (state: { status: EngineStatus | null }) => {
  const slot = state.status?.musicSlot?.state;
  return slot === "notConnected" || slot === "connecting";
};

function EngineNotice({
  engine,
  status,
}: {
  engine: TransportState["engine"];
  status: TransportState["status"];
}) {
  const { t } = useTranslation();
  const problem = useEngineStatus((state) => state.status?.problem ?? null);
  const away = useEngineStatus(slot1Away);
  const output = useSettings((state) => state.settings.audioOutput);
  const ltc = useEngineStatus((state) => goneWithLtc(state.status, output, state.lastOpen));
  // Slot 1's state may be Failed or NoDevice rather than waiting (a dead device still listed,
  // System default): the device is gone all the same.
  const gone = away || problem?.code === "deviceLost";
  let key: string | null = null;
  if (engine === "mock") key = "transport.noEngine";
  else if (gone) key = deviceGoneKey(status, ltc);
  // Neither is about the device: told even while one is open.
  else if (problem?.code === "media" || problem?.code === "cache") key = NOTICES[problem.code];
  // No device and no problem is the engine still opening one (at start-up, or between losing a
  // device and saying so): only a reported problem is told.
  else if (engine === "none" && problem && problem.code !== "deviceLost") {
    key = NOTICES[problem.code];
  }
  if (!key) return null;
  // Said on the bar, not only in the tooltip: the operator needs the remedy at once.
  const text = key === NOTICES.media && problem ? mediaProblemText(problem, t) : t(key);
  const alert = engine !== "mock" && gone;
  return (
    <span
      className={alert ? "transport-notice transport-notice-alert" : "transport-notice"}
      data-testid="transport-notice"
      role={alert ? "alert" : undefined}
      title={
        alert
          ? wholeAlert(text, problem?.message)
          : engine === "mock"
            ? text
            : (problem?.message ?? text)
      }
    >
      {text}
    </span>
  );
}

// The track's or the cache's problem while the bar's first notice tells another.
function BesideNotice(props: {
  engine: TransportState["engine"];
  field: "mediaProblem" | "cacheProblem";
}) {
  const { engine, field } = props;
  const { t } = useTranslation();
  const problem = useEngineStatus((state) => state.status?.problem ?? null);
  const own = useEngineStatus((state) => state.status?.[field] ?? null);
  const away = useEngineStatus(slot1Away);
  // EngineNotice tells a lost slot 1 before the problem it holds.
  if (engine === "mock" || !own || (problem?.code === own.code && !away)) return null;
  const text = own.code === "media" ? mediaProblemText(own, t) : t(NOTICES.cache);
  return (
    <span
      className="transport-notice"
      data-testid={field === "mediaProblem" ? "media-notice" : "cache-notice"}
      title={own.message}
    >
      {text}
    </span>
  );
}

// A device that carries LTC is gone while the music plays on: told in Show Mode too.
function LtcSlotNotice() {
  const { t } = useTranslation();
  const slots = useEngineStatus((state) => state.status?.ltcSlots);
  const output = useSettings((state) => state.settings.audioOutput);
  const gone = (slots ?? []).flatMap((slot, index) =>
    slot.state === "lost" || slot.state === "failed" ? [{ n: index + 2, slot, index }] : [],
  );
  if (gone.length === 0) return null;
  // As the engine counts it: only music routes the device had are heard.
  const playedMusic = ({ slot, index }: (typeof gone)[number]) => {
    const wanted = output.ltcSlots[index];
    if (!wanted || wanted.device === null) return false;
    const width = Math.min(slot.lastChannels ?? MAX_CHANNELS, MAX_CHANNELS);
    return slotRoutingFor(output.routes, wanted, wanted.device, width).some(carriesMusic);
  };
  const music = gone.filter(playedMusic).map(({ n }) => t("transport.ltcMusicLost", { n }));
  const ltcOnly = gone.some((one) => !playedMusic(one));
  const text = [...music, ...(ltcOnly ? [t("transport.ltcLost")] : [])].join(" · ");
  const slotNames = gone.map(({ n }) => t("settings.audio.slot", { n })).join(", ");
  return (
    <span
      className="transport-notice transport-notice-alert"
      data-testid="ltc-slot-notice"
      role="alert"
      title={wholeAlert(text, slotNames)}
    >
      {text}
    </span>
  );
}

// An alert can be cut short, so its tooltip holds the text as well as the detail.
function wholeAlert(text: string, detail?: string | null) {
  return detail ? `${text}\n${detail}` : text;
}

// One alert for both outputs: two would not fit in the smallest window.
function OutputNotice() {
  const { t } = useTranslation();
  const mtc = useEngineStatus((state) => state.status?.mtc);
  const artnet = useEngineStatus((state) => state.status?.artnet);
  const failed = [
    { name: "MTC", output: mtc },
    { name: "Art-Net", output: artnet },
  ].flatMap(({ name, output }) =>
    output?.state === "failed" ? [{ name, message: output.message }] : [],
  );
  if (failed.length === 0) return null;
  const text = t("transport.outputFailed", { outputs: failed.map(({ name }) => name).join(", ") });
  const detail =
    failed.length === 1
      ? failed[0]?.message
      : failed.flatMap(({ name, message }) => (message ? [`${name}: ${message}`] : [])).join("\n");
  return (
    <span
      className="transport-notice transport-notice-alert"
      data-testid="output-notice"
      role="alert"
      title={wholeAlert(text, detail)}
    >
      {text}
    </span>
  );
}

// What is wrong with the timecode coming in. It stays beside the engine's own problems.
function TimecodeInNotice() {
  const text = useTimecodeInProblem();
  if (!text) return null;
  return (
    <span className="transport-notice" data-testid="timecode-in-notice" title={text}>
      {text}
    </span>
  );
}

// While a slider is held, the engine hears every step; the settings file is written on release.
// OUT shares its level with OSC, so the last one to move it wins.
function Levels() {
  const { t } = useTranslation();
  const { backend } = useServices();
  const saved = useSettings((state) => state.settings);
  const live = useLiveVolume((state) => state.db);
  const [dragging, setDragging] = useState<{ ltcLevelDb?: number }>({});
  const volumeDb = live ?? saved.audioOutput.volumeDb;
  const ltcLevelDb = dragging.ltcLevelDb ?? saved.timecode.ltc.levelDb;
  const ltcMuted = saved.timecode.ltc.muted;
  const oscMuted = saved.osc.muted;
  const off = !backend.audio;

  const tell = (levels: EngineLevels) => backend.audio?.setLevels(levels);
  const dragLtc = (ltcLevel: number) => {
    setDragging({ ltcLevelDb: ltcLevel });
    tell({ volumeDb: currentVolumeDb(), ltcLevelDb: ltcLevel, ltcMuted });
  };
  const dragVolume = (db: number) => {
    useLiveVolume.setState({ db });
    tell({ volumeDb: db, ltcLevelDb, ltcMuted });
  };
  const release = () => {
    const ltc = useSettings.getState().settings.timecode.ltc;
    if (dragging.ltcLevelDb !== undefined && dragging.ltcLevelDb !== ltc.levelDb) {
      stageVolume();
      void updateSection("timecode", { ltc: { ...ltc, levelDb: dragging.ltcLevelDb } });
    } else {
      saveVolume();
    }
    setDragging({});
  };
  const releaseOn = { onPointerUp: release, onKeyUp: release, onBlur: release };
  const db = (value: number) => t("transport.db", { value: formatVolumeDb(value) });

  return (
    <div className="transport-levels">
      <label className="transport-level">
        <span className="transport-level-name">OUT</span>
        <input
          type="range"
          aria-label={t("transport.volume")}
          min={SILENT_DB}
          max={0}
          step={1}
          value={volumeDb}
          disabled={off}
          onChange={(event) => dragVolume(Number(event.target.value))}
          {...releaseOn}
        />
        <span className="transport-level-db tabular">
          {volumeDb <= SILENT_DB ? t("transport.volumeOff") : db(volumeDb)}
        </span>
      </label>
      <label className="transport-level">
        <span className="transport-level-name">LTC</span>
        <input
          type="range"
          aria-label={t("transport.ltcLevel")}
          min={-40}
          max={0}
          step={1}
          value={ltcLevelDb}
          disabled={off}
          onChange={(event) => dragLtc(Number(event.target.value))}
          {...releaseOn}
        />
        <span className="transport-level-db tabular">{db(ltcLevelDb)}</span>
      </label>
      <button
        type="button"
        className="icon-button"
        aria-label={t("transport.muteLtc")}
        title={t("transport.muteLtc")}
        aria-pressed={ltcMuted}
        disabled={off}
        onClick={() => {
          const ltc = useSettings.getState().settings.timecode.ltc;
          const muted = !ltc.muted;
          stageVolume();
          void updateSection("timecode", { ltc: { ...ltc, muted } });
          tell({ volumeDb, ltcLevelDb, ltcMuted: muted });
        }}
      >
        {ltcMuted ? (
          <VolumeX size={16} aria-hidden="true" />
        ) : (
          <Volume2 size={16} aria-hidden="true" />
        )}
      </button>
      <button
        type="button"
        className="icon-button"
        aria-label={t("transport.muteOsc")}
        title={t("transport.muteOsc")}
        aria-pressed={oscMuted}
        disabled={off}
        onClick={() =>
          void updateSection("osc", { muted: !useSettings.getState().settings.osc.muted })
        }
      >
        {oscMuted ? (
          <RadioOff size={16} aria-hidden="true" />
        ) : (
          <Radio size={16} aria-hidden="true" />
        )}
      </button>
    </div>
  );
}
