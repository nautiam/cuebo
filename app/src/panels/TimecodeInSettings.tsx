import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  type AudioInputDevice,
  type ChaseMode,
  type InSource,
  MAX_FREEWHEEL_FRAMES,
  type NetworkInterface,
  type TimecodeInSettings,
} from "../backend/port";
import { updateSection, useSettings } from "../settings/store";
import { useShowMode } from "../show/showMode";
import { useEngineStatus } from "../transport/engineStatus";
import { IntField } from "./IntField";
import { useTimecodeInProblem } from "./timecodeInText";

const SOURCES: InSource[] = ["disabled", "ltc", "mtc", "artnet"];
const MODES: ChaseMode[] = ["follow", "chase"];
const MAX_OFFSET = 30;
const MAX_STREAM = 255;
const WHOLE = /^\d+$/;
// A device the engine did not list still has the channels the file says it had.
const DEFAULT_CHANNELS = 2;

const save = (patch: Partial<TimecodeInSettings>) => void updateSection("timecodeIn", patch);
const current = () => useSettings.getState().settings.timecodeIn;

/** Two MIDI endpoints cannot be the same port: what is sent would come straight back in. */
export function samePort(a: string | null, b: string | null): boolean {
  return a !== null && b !== null && a.trim() === b.trim();
}

/** A stream number from 0 to 255; null for an empty text, which takes every stream. */
function parseStream(text: string): { ok: true; value: number | null } | { ok: false } {
  const trimmed = text.trim();
  if (trimmed === "") return { ok: true, value: null };
  if (!WHOLE.test(trimmed) || Number(trimmed) > MAX_STREAM) return { ok: false };
  return { ok: true, value: Number(trimmed) };
}

export function TimecodeInGroup(props: {
  off: boolean;
  devices: AudioInputDevice[];
  ports: string[];
  interfaces: NetworkInterface[];
  onRefreshInputs(): void;
  onRefreshInterfaces(): void;
}) {
  const { off, devices, ports, interfaces, onRefreshInputs, onRefreshInterfaces } = props;
  const { t } = useTranslation();
  const settings = useSettings((state) => state.settings.timecodeIn);
  const locked = useShowMode((state) => state.on);
  const incoming = useEngineStatus((state) => state.status?.timecodeIn ?? null);
  const problem = useTimecodeInProblem();
  const virtual = useEngineStatus((state) => state.status?.virtualMidi) ?? true;
  const set = save;
  const { source } = settings;

  return (
    <fieldset className="settings-group">
      <legend>{t("timecodeIn.title")}</legend>
      <label className="field">
        {t("timecodeIn.source")}
        <select
          value={source}
          disabled={off || locked}
          onChange={(event) => set({ source: event.target.value as InSource })}
        >
          {SOURCES.map((one) => (
            <option key={one} value={one}>
              {t(`timecodeIn.sources.${one}`)}
            </option>
          ))}
        </select>
      </label>

      {source === "ltc" ? (
        <LtcFields off={off} devices={devices} onRefresh={onRefreshInputs} />
      ) : null}
      {source === "mtc" ? (
        <MtcFields off={off} ports={ports} virtual={virtual} onRefresh={onRefreshInputs} />
      ) : null}
      {source === "artnet" ? (
        <ArtnetFields off={off} interfaces={interfaces} onRefresh={onRefreshInterfaces} />
      ) : null}

      {source === "disabled" ? null : (
        <>
          <fieldset className="settings-radios">
            <legend>{t("timecodeIn.mode")}</legend>
            {MODES.map((mode) => (
              <label key={mode}>
                <input
                  type="radio"
                  name="settings-timecode-in-mode"
                  checked={settings.mode === mode}
                  disabled={off || locked}
                  onChange={() => set({ mode })}
                />
                {t(`timecodeIn.modes.${mode}`)}
              </label>
            ))}
          </fieldset>
          <IntField
            label={t("settings.timecodeOptions.offset")}
            value={settings.offsetFrames}
            min={-MAX_OFFSET}
            max={MAX_OFFSET}
            disabled={off}
            onSave={(offsetFrames) => set({ offsetFrames })}
          />
          <IntField
            label={t("timecodeIn.freewheel")}
            value={settings.freewheelFrames}
            min={0}
            max={MAX_FREEWHEEL_FRAMES}
            disabled={off}
            onSave={(freewheelFrames) => set({ freewheelFrames })}
          />
          <p className="settings-status" role="status">
            <span data-testid="timecode-in-state">
              {t(`timecodeIn.state.${incoming?.state ?? "off"}`)}
            </span>
            {problem && !(source === "ltc" && incoming?.problem === "inputDevice") ? (
              <span className="settings-status-detail">{problem}</span>
            ) : null}
          </p>
        </>
      )}
    </fieldset>
  );
}

function LtcFields(props: { off: boolean; devices: AudioInputDevice[]; onRefresh(): void }) {
  const { off, devices, onRefresh } = props;
  const { t } = useTranslation();
  const ltc = useSettings((state) => state.settings.timecodeIn.ltc);
  const incoming = useEngineStatus((state) => state.status?.timecodeIn ?? null);
  const opened = incoming?.device ?? null;
  const chosen = devices.find((device) => device.name === ltc.device);
  const gone = ltc.device !== null && !chosen;
  // A twin back under another label is the device chosen, open under that label.
  const openAs = gone && opened ? devices.find((device) => device.name === opened) : undefined;
  const name = ltc.device ?? t("settings.audio.systemDefault");
  const line = opened
    ? t("timecodeIn.inUse", { name: opened })
    : incoming?.problem === "inputDevice"
      ? t("timecodeIn.notOpen", { name })
      : null;
  const channelCount = chosen
    ? chosen.channels
    : Math.max(DEFAULT_CHANNELS, ltc.channel + 1, ...devices.map((device) => device.channels));
  const channels = Array.from({ length: channelCount }, (_, channel) => channel);
  const set = (patch: Partial<TimecodeInSettings["ltc"]>) =>
    save({ ltc: { ...current().ltc, ...patch } });

  return (
    <>
      <div className="settings-device">
        <label className="field">
          {t("timecodeIn.inputDevice")}
          <select
            value={ltc.device ?? ""}
            disabled={off}
            onChange={(event) => {
              const device = event.target.value || null;
              const channels = devices.find((one) => one.name === device)?.channels;
              // A channel the new device does not have goes back to the first.
              set({
                device,
                channel: channels !== undefined && ltc.channel >= channels ? 0 : ltc.channel,
              });
            }}
          >
            <option value="">{t("settings.audio.systemDefault")}</option>
            {devices.map((device) => (
              <option key={device.name} value={device.name}>
                {t("settings.audio.deviceOption", { name: device.name, channels: device.channels })}
              </option>
            ))}
            {gone && ltc.device ? (
              <option value={ltc.device}>
                {openAs
                  ? t("settings.audio.deviceOption", {
                      name: ltc.device,
                      channels: openAs.channels,
                    })
                  : t("settings.audio.notConnected", { name: ltc.device })}
              </option>
            ) : null}
          </select>
        </label>
        <button type="button" className="button" disabled={off} onClick={onRefresh}>
          {t("settings.audio.refresh")}
        </button>
      </div>
      {line ? (
        <p className="settings-status" data-testid="ltc-in-device">
          {line}
        </p>
      ) : null}
      <label className="field settings-narrow">
        {t("timecodeIn.channel")}
        <select
          value={ltc.channel}
          disabled={off}
          onChange={(event) => set({ channel: Number(event.target.value) })}
        >
          {channels.map((channel) => (
            <option key={channel} value={channel}>
              {t("settings.audio.channel", { n: channel + 1 })}
            </option>
          ))}
        </select>
      </label>
    </>
  );
}

function MtcFields(props: { off: boolean; ports: string[]; virtual: boolean; onRefresh(): void }) {
  const { off, ports, virtual, onRefresh } = props;
  const { t } = useTranslation();
  const mtc = useSettings((state) => state.settings.timecodeIn.mtc);
  const outPort = useSettings((state) => state.settings.timecode.mtc.port);
  const [refused, setRefused] = useState(false);
  // The two can already be the same when the settings were written by hand.
  const conflict = refused || samePort(mtc.port, outPort);
  const gone = mtc.port !== null && !ports.includes(mtc.port);

  return (
    <>
      <div className="settings-device">
        <label className="field">
          {t("settings.timecodeOptions.midiPort")}
          <select
            value={mtc.port ?? ""}
            disabled={off}
            onChange={(event) => {
              const port = event.target.value || null;
              if (samePort(port, useSettings.getState().settings.timecode.mtc.port)) {
                setRefused(true);
                return;
              }
              setRefused(false);
              save({ mtc: { port } });
            }}
          >
            {virtual ? (
              <option value="">{t("timecodeIn.virtualPort")}</option>
            ) : mtc.port === null ? (
              <option value="">{t("settings.timecodeOptions.choosePort")}</option>
            ) : null}
            {ports.map((port) => (
              <option key={port} value={port}>
                {port}
              </option>
            ))}
            {gone && mtc.port ? (
              <option value={mtc.port}>
                {t("settings.audio.notConnected", { name: mtc.port })}
              </option>
            ) : null}
          </select>
        </label>
        <button type="button" className="button" disabled={off} onClick={onRefresh}>
          {t("settings.audio.refresh")}
        </button>
      </div>
      {virtual || ports.length > 0 ? null : (
        <p className="settings-hint">{t("settings.timecodeOptions.loopMidi")}</p>
      )}
      {conflict ? (
        <p className="field-error" role="alert">
          {t("timecodeIn.portConflict")}
        </p>
      ) : null}
    </>
  );
}

function ArtnetFields(props: { off: boolean; interfaces: NetworkInterface[]; onRefresh(): void }) {
  const { off, interfaces, onRefresh } = props;
  const { t } = useTranslation();
  const artnet = useSettings((state) => state.settings.timecodeIn.artnet);
  const saved = artnet.stream === null ? "" : String(artnet.stream);
  const [text, setText] = useState(saved);
  // A saved change from elsewhere (Restore Defaults) replaces what is in the field.
  useEffect(() => setText(saved), [saved]);
  const parsed = parseStream(text);
  const gone =
    artnet.interface !== null && !interfaces.some((network) => network.name === artnet.interface);
  const set = (patch: Partial<TimecodeInSettings["artnet"]>) =>
    save({ artnet: { ...current().artnet, ...patch } });
  const commit = () => {
    if (parsed.ok && parsed.value !== current().artnet.stream) set({ stream: parsed.value });
  };

  return (
    <>
      <div className="settings-device">
        <label className="field">
          {t("settings.timecodeOptions.interface")}
          <select
            value={artnet.interface ?? ""}
            disabled={off}
            onChange={(event) => set({ interface: event.target.value || null })}
          >
            <option value="">{t("settings.timecodeOptions.automatic")}</option>
            {interfaces.map((network) => (
              <option key={network.name} value={network.name}>
                {t("settings.timecodeOptions.interfaceOption", {
                  name: network.name,
                  address: network.address,
                })}
              </option>
            ))}
            {gone && artnet.interface ? (
              <option value={artnet.interface}>
                {t("settings.audio.notConnected", { name: artnet.interface })}
              </option>
            ) : null}
          </select>
        </label>
        <button type="button" className="button" disabled={off} onClick={onRefresh}>
          {t("settings.audio.refresh")}
        </button>
      </div>
      <div className="settings-narrow">
        <label className="field">
          {t("timecodeIn.stream")}
          <input
            type="text"
            inputMode="numeric"
            className="tabular"
            value={text}
            disabled={off}
            aria-invalid={parsed.ok ? undefined : true}
            onChange={(event) => setText(event.target.value)}
            onBlur={commit}
            onKeyDown={(event) => {
              if (event.key !== "Enter") return;
              event.preventDefault();
              commit();
            }}
          />
        </label>
        {parsed.ok ? null : <span className="field-error">{t("timecodeIn.streamError")}</span>}
      </div>
    </>
  );
}
