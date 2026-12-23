import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  type AudioInputDevice,
  DEFAULT_SETTINGS,
  type NetworkInterface,
  type OutputStatus,
  type Settings,
} from "../backend/port";
import { useServices } from "../services";
import { updateSection, updateSettings, useSettings } from "../settings/store";
import { useEngineStatus } from "../transport/engineStatus";
import { currentVolumeDb, stageVolume } from "../transport/volume";
import { IntField } from "./IntField";
import { samePort, TimecodeInGroup } from "./TimecodeInSettings";
import "./settings.css";

type Timecode = Settings["timecode"];

const MAX_OFFSET = 30;
const IPV4_PART = /^(0|[1-9]\d{0,2})$/;

/** Four numbers from 0 to 255 joined by dots, with no spaces and no leading zeros. */
export function isIpv4(text: string): boolean {
  const parts = text.split(".");
  return parts.length === 4 && parts.every((part) => IPV4_PART.test(part) && Number(part) <= 255);
}

const save = (patch: Partial<Timecode>) => void updateSection("timecode", patch);
const current = () => useSettings.getState().settings.timecode;

export function TimecodeSettings() {
  const { t } = useTranslation();
  const { audio } = useServices().backend;
  const [ports, setPorts] = useState<string[]>([]);
  const [interfaces, setInterfaces] = useState<NetworkInterface[]>([]);
  const [inputDevices, setInputDevices] = useState<AudioInputDevice[]>([]);
  const [inputPorts, setInputPorts] = useState<string[]>([]);

  const refreshPorts = useCallback(async () => {
    if (!audio) return;
    try {
      setPorts(await audio.midiPorts());
    } catch {
      setPorts([]);
    }
  }, [audio]);
  const refreshInterfaces = useCallback(async () => {
    if (!audio) return;
    try {
      setInterfaces(await audio.networkInterfaces());
    } catch {
      setInterfaces([]);
    }
  }, [audio]);
  const refreshInputs = useCallback(async () => {
    if (!audio) return;
    try {
      setInputDevices(await audio.inputDevices());
    } catch {
      setInputDevices([]);
    }
    try {
      setInputPorts(await audio.midiInputPorts());
    } catch {
      setInputPorts([]);
    }
  }, [audio]);
  useEffect(() => void refreshInputs(), [refreshInputs]);
  useEffect(() => void refreshPorts(), [refreshPorts]);
  useEffect(() => void refreshInterfaces(), [refreshInterfaces]);

  const off = !audio;
  return (
    <>
      {audio ? null : <p className="settings-hint">{t("transport.noEngine")}</p>}
      <div className="settings-list">
        <TimecodeInGroup
          off={off}
          devices={inputDevices}
          ports={inputPorts}
          interfaces={interfaces}
          onRefreshInputs={() => void refreshInputs()}
          onRefreshInterfaces={() => void refreshInterfaces()}
        />
        <h3 className="settings-subtitle">{t("timecodeIn.out")}</h3>
        <LtcGroup off={off} />
        <MtcGroup off={off} ports={ports} onRefresh={() => void refreshPorts()} />
        <ArtnetGroup off={off} interfaces={interfaces} onRefresh={() => void refreshInterfaces()} />
      </div>
      <button
        type="button"
        className="button settings-restore"
        disabled={off}
        onClick={() => {
          stageVolume();
          void updateSettings({
            timecode: structuredClone(DEFAULT_SETTINGS.timecode),
            timecodeIn: structuredClone(DEFAULT_SETTINGS.timecodeIn),
          });
        }}
      >
        {t("settings.restore")}
      </button>
    </>
  );
}

function LtcGroup({ off }: { off: boolean }) {
  const { t } = useTranslation();
  const { audio } = useServices().backend;
  const ltc = useSettings((state) => state.settings.timecode.ltc);
  const [dragging, setDragging] = useState<number | null>(null);
  const levelDb = dragging ?? ltc.levelDb;
  const tell = (ltcLevelDb: number, ltcMuted: boolean) =>
    audio?.setLevels({
      volumeDb: currentVolumeDb(),
      ltcLevelDb,
      ltcMuted,
    });
  const release = () => {
    const saved = current().ltc;
    if (dragging !== null && dragging !== saved.levelDb) {
      stageVolume();
      save({ ltc: { ...saved, levelDb: dragging } });
    }
    setDragging(null);
  };

  return (
    <fieldset className="settings-group">
      <legend>LTC</legend>
      <label className="settings-level">
        <span>{t("transport.ltcLevel")}</span>
        <input
          type="range"
          aria-label={t("transport.ltcLevel")}
          min={-40}
          max={0}
          step={1}
          value={levelDb}
          disabled={off}
          onChange={(event) => {
            const value = Number(event.target.value);
            setDragging(value);
            tell(value, ltc.muted);
          }}
          onPointerUp={release}
          onKeyUp={release}
          onBlur={release}
        />
        <span className="tabular">{t("transport.db", { value: levelDb })}</span>
      </label>
      <label className="settings-check">
        <input
          type="checkbox"
          checked={ltc.muted}
          disabled={off}
          onChange={(event) => {
            const muted = event.target.checked;
            stageVolume();
            save({ ltc: { ...current().ltc, muted } });
            tell(levelDb, muted);
          }}
        />
        {t("transport.muteLtc")}
      </label>
    </fieldset>
  );
}

function MtcGroup(props: { off: boolean; ports: string[]; onRefresh(): void }) {
  const { off, ports, onRefresh } = props;
  const { t } = useTranslation();
  const mtc = useSettings((state) => state.settings.timecode.mtc);
  const status = useEngineStatus((state) => state.status);
  // Until the engine says otherwise, the virtual port is offered as on most systems.
  const virtual = status?.virtualMidi ?? true;
  const set = (patch: Partial<Timecode["mtc"]>) => save({ mtc: { ...current().mtc, ...patch } });
  const gone = mtc.port !== null && !ports.includes(mtc.port);
  const inPort = useSettings((state) => state.settings.timecodeIn.mtc.port);
  const [refused, setRefused] = useState(false);
  // Stock Windows always lists its GS synth: on its own it is no port to send MTC to.
  const noPort = ports.every((port) => port.startsWith("Microsoft GS"));

  return (
    <fieldset className="settings-group">
      <legend>MTC</legend>
      <label className="settings-check">
        <input
          type="checkbox"
          checked={mtc.enabled}
          disabled={off}
          onChange={(event) => set({ enabled: event.target.checked })}
        />
        {t("settings.timecodeOptions.sendMtc")}
      </label>
      <div className="settings-device">
        <label className="field">
          {t("settings.timecodeOptions.midiPort")}
          <select
            value={mtc.port ?? ""}
            disabled={off}
            onChange={(event) => {
              const port = event.target.value || null;
              // What is sent on the port the timecode in listens to would come back in.
              if (samePort(port, inPort)) {
                setRefused(true);
                return;
              }
              setRefused(false);
              set({ port });
            }}
          >
            {virtual ? (
              <option value="">{t("settings.timecodeOptions.virtualPort")}</option>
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
      {virtual || !noPort ? null : (
        <p className="settings-hint">{t("settings.timecodeOptions.loopMidi")}</p>
      )}
      {refused ? (
        <p className="field-error" role="alert">
          {t("timecodeIn.portConflict")}
        </p>
      ) : null}
      <OffsetField
        value={mtc.offsetFrames}
        disabled={off}
        onSave={(offsetFrames) => set({ offsetFrames })}
      />
      <OutputLine output={status?.mtc ?? null} />
    </fieldset>
  );
}

function ArtnetGroup(props: { off: boolean; interfaces: NetworkInterface[]; onRefresh(): void }) {
  const { off, interfaces, onRefresh } = props;
  const { t } = useTranslation();
  const artnet = useSettings((state) => state.settings.timecode.artnet);
  const status = useEngineStatus((state) => state.status);
  const [address, setAddress] = useState(artnet.address);
  // A saved change from elsewhere (Restore Defaults) replaces what is in the field.
  useEffect(() => setAddress(artnet.address), [artnet.address]);
  const set = (patch: Partial<Timecode["artnet"]>) =>
    save({ artnet: { ...current().artnet, ...patch } });
  const gone =
    artnet.interface !== null && !interfaces.some((network) => network.name === artnet.interface);
  const valid = isIpv4(address);
  const saveAddress = () => {
    if (valid && address !== current().artnet.address) set({ address });
  };

  return (
    <fieldset className="settings-group">
      <legend>Art-Net</legend>
      <label className="settings-check">
        <input
          type="checkbox"
          checked={artnet.enabled}
          disabled={off}
          onChange={(event) => set({ enabled: event.target.checked })}
        />
        {t("settings.timecodeOptions.sendArtnet")}
      </label>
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
      <div className="settings-radios">
        {(["broadcast", "unicast"] as const).map((mode) => (
          <label key={mode}>
            <input
              type="radio"
              name="settings-artnet-mode"
              checked={artnet.mode === mode}
              disabled={off}
              onChange={() => set({ mode })}
            />
            {t(`settings.timecodeOptions.${mode}`)}
          </label>
        ))}
      </div>
      {artnet.mode === "unicast" ? (
        <div className="settings-narrow">
          <label className="field">
            {t("settings.timecodeOptions.address")}
            <input
              type="text"
              inputMode="decimal"
              className="tabular"
              value={address}
              disabled={off}
              aria-invalid={valid ? undefined : true}
              onChange={(event) => setAddress(event.target.value)}
              // Saved only once typed: "192.168.1.2" is a valid address on the way to ".20".
              onBlur={saveAddress}
              onKeyDown={(event) => {
                if (event.key !== "Enter") return;
                event.preventDefault();
                saveAddress();
              }}
            />
          </label>
          {valid ? null : (
            <span className="field-error">{t("settings.timecodeOptions.addressError")}</span>
          )}
        </div>
      ) : null}
      <OffsetField
        value={artnet.offsetFrames}
        disabled={off}
        onSave={(offsetFrames) => set({ offsetFrames })}
      />
      <OutputLine output={status?.artnet ?? null} />
    </fieldset>
  );
}

function OffsetField(props: { value: number; disabled: boolean; onSave(value: number): void }) {
  const { t } = useTranslation();
  return (
    <IntField
      label={t("settings.timecodeOptions.offset")}
      min={-MAX_OFFSET}
      max={MAX_OFFSET}
      {...props}
    />
  );
}

function OutputLine({ output }: { output: OutputStatus | null }) {
  const { t } = useTranslation();
  if (!output) return null;
  return (
    <p className="settings-status">
      <span>{t(`settings.timecodeOptions.state.${output.state}`)}</span>
      {output.state === "failed" && output.message ? (
        <span className="settings-status-detail">{output.message}</span>
      ) : null}
    </p>
  );
}
