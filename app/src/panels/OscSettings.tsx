import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  DEFAULT_SETTINGS,
  MAX_OSC_DESTINATIONS,
  type NetworkInterface,
  type OscSettings as Osc,
  type OscDestination,
} from "../backend/port";
import { useServices } from "../services";
import { updateSection, updateSettings, useSettings } from "../settings/store";
import { useShowMode } from "../show/showMode";
import { useEngineStatus } from "../transport/engineStatus";
import { IntField } from "./IntField";
import "./settings.css";
import { isIpv4 } from "./TimecodeSettings";

const MAX_OFFSET_MS = 250;
const LOCAL = "127.0.0.1";
const NEW_PORT = 9000;

const save = (patch: Partial<Osc>) => void updateSection("osc", patch);
const current = () => useSettings.getState().settings.osc;
const isPort = (text: string) =>
  /^\d{1,5}$/.test(text) && Number(text) >= 1 && Number(text) <= 65535;

/** The address Cuebo listens on, or null when the interface is one the list does not have. */
function listenAddress(listen: Osc["listen"], interfaces: readonly NetworkInterface[]) {
  if (listen.interface === null) return LOCAL;
  return interfaces.find((one) => one.name === listen.interface)?.address ?? null;
}

/** Whether sending to `host` and `port` would be heard by Cuebo itself. */
const hearsItself = (host: string, port: number, listen: Osc["listen"], address: string | null) =>
  address !== null && host === address && port === listen.port;

export function OscSettings() {
  const { t } = useTranslation();
  const { audio } = useServices().backend;
  const osc = useSettings((state) => state.settings.osc);
  const locked = useShowMode((state) => state.on);
  const [interfaces, setInterfaces] = useState<NetworkInterface[]>([]);
  const refreshInterfaces = useCallback(async () => {
    if (!audio) return;
    try {
      setInterfaces(await audio.networkInterfaces());
    } catch {
      setInterfaces([]);
    }
  }, [audio]);
  useEffect(() => void refreshInterfaces(), [refreshInterfaces]);

  const off = !audio || locked;
  const full = osc.destinations.length >= MAX_OSC_DESTINATIONS;
  const address = listenAddress(osc.listen, interfaces);

  const add = () => {
    const taken = new Set(osc.destinations.map((one) => one.name.toLowerCase()));
    let n = 1;
    while (taken.has(`destination ${n}`)) n++;
    let port = NEW_PORT;
    while (hearsItself(LOCAL, port, osc.listen, address)) port++;
    const next: OscDestination = {
      name: `Destination ${n}`,
      host: LOCAL,
      port,
      interface: null,
      offsetMs: 0,
    };
    save({ destinations: [...osc.destinations, next] });
  };

  return (
    <>
      {audio ? null : <p className="settings-hint">{t("transport.noEngine")}</p>}
      <h3 className="settings-subtitle">{t("osc.out")}</h3>
      <div className="settings-list">
        <label className="settings-check">
          <input
            type="checkbox"
            checked={osc.send}
            disabled={off}
            onChange={(event) => save({ send: event.target.checked })}
          />
          {t("osc.send")}
        </label>
        <p className="settings-hint">{t("osc.sendHint")}</p>
        <label className="settings-check">
          <input
            type="checkbox"
            checked={osc.sendState}
            disabled={off}
            onChange={(event) => save({ sendState: event.target.checked })}
          />
          {t("osc.sendState")}
        </label>
        <p className="settings-hint">{t("osc.sendStateHint")}</p>
        {osc.destinations.length === 0 ? (
          <p className="settings-hint">{t("osc.noDestinations")}</p>
        ) : null}
        {osc.destinations.map((destination, index) => (
          <Destination
            // The list has no identity but its order; a name can be edited.
            // biome-ignore lint/suspicious/noArrayIndexKey: destinations are told apart by place
            key={index}
            index={index}
            destination={destination}
            interfaces={interfaces}
            address={address}
            off={off}
            onRefresh={() => void refreshInterfaces()}
          />
        ))}
        <div className="settings-buttons">
          <button type="button" className="button" disabled={off || full} onClick={add}>
            {t("osc.add")}
          </button>
        </div>
        {full ? (
          <p className="settings-hint">{t("osc.limit", { max: MAX_OSC_DESTINATIONS })}</p>
        ) : null}
      </div>

      <h3 className="settings-subtitle">{t("osc.in")}</h3>
      <Listen off={off} interfaces={interfaces} address={address} />

      <button
        type="button"
        className="button settings-restore"
        disabled={off}
        onClick={() => void updateSettings({ osc: structuredClone(DEFAULT_SETTINGS.osc) })}
      >
        {t("settings.restore")}
      </button>
    </>
  );
}

/** A text saved when the field is left or on Enter, once it passes `check`; else its reason shows. */
function CommitField(props: {
  label: string;
  value: string;
  disabled: boolean;
  check(text: string): string | null;
  onCommit(text: string): void;
  className?: string;
  /** What is wrong with the saved value, shown before anything is typed. */
  saved?: string | null;
}) {
  const { label, value, disabled, check, onCommit } = props;
  const [text, setText] = useState(value);
  const [refused, setRefused] = useState<string | null>(null);
  const problem = refused ?? props.saved;
  useEffect(() => {
    setText(value);
    setRefused(null);
  }, [value]);
  const commit = () => {
    const found = check(text);
    setRefused(found);
    if (!found && text !== value) onCommit(text);
  };
  return (
    <div className={props.className ?? "settings-narrow"}>
      <label className="field">
        {label}
        <input
          type="text"
          className="tabular"
          value={text}
          disabled={disabled}
          aria-invalid={problem ? true : undefined}
          onChange={(event) => setText(event.target.value)}
          onBlur={commit}
          onKeyDown={(event) => {
            if (event.key !== "Enter") return;
            event.preventDefault();
            commit();
          }}
        />
      </label>
      {problem ? <span className="field-error">{problem}</span> : null}
    </div>
  );
}

function Destination(props: {
  index: number;
  destination: OscDestination;
  interfaces: NetworkInterface[];
  address: string | null;
  off: boolean;
  onRefresh(): void;
}) {
  const { index, destination, interfaces, address, off, onRefresh } = props;
  const { t } = useTranslation();
  const listen = useSettings((state) => state.settings.osc.listen);
  const status = useEngineStatus((state) => state.status?.osc ?? null);
  const set = (patch: Partial<OscDestination>) => {
    const all = current().destinations;
    save({ destinations: all.map((one, at) => (at === index ? { ...one, ...patch } : one)) });
  };
  const gone =
    destination.interface !== null && !interfaces.some((one) => one.name === destination.interface);
  const live =
    status?.out.find((one) => one.name === destination.name) ?? status?.out[index] ?? null;
  const self = t("osc.sameAsListen");

  const checkName = (text: string) => {
    const name = text.trim();
    if (name === "") return t("osc.nameErrors.empty");
    // The name goes between brackets at the start of a cell.
    if (/[[\]]/.test(name)) return t("osc.nameErrors.brackets");
    const others = current().destinations.filter((_, at) => at !== index);
    if (others.some((one) => one.name.toLowerCase() === name.toLowerCase())) {
      return t("osc.nameErrors.taken");
    }
    return null;
  };
  const checkHost = (text: string) => {
    const host = text.trim();
    if (!isIpv4(host)) return t("osc.hostError");
    return hearsItself(host, destination.port, listen, address) ? self : null;
  };
  const checkPort = (text: string) => {
    const port = text.trim();
    if (!isPort(port)) return t("osc.portError");
    return hearsItself(destination.host, Number(port), listen, address) ? self : null;
  };

  return (
    <fieldset className="settings-group">
      <legend>{t("osc.destinationOf", { n: index + 1 })}</legend>
      <CommitField
        label={t("osc.name")}
        value={destination.name}
        disabled={off}
        check={checkName}
        onCommit={(text) => set({ name: text.trim() })}
      />
      <CommitField
        label={t("osc.host")}
        value={destination.host}
        disabled={off}
        check={checkHost}
        onCommit={(text) => set({ host: text.trim() })}
      />
      <CommitField
        label={t("osc.port")}
        value={String(destination.port)}
        disabled={off}
        check={checkPort}
        onCommit={(text) => set({ port: Number(text.trim()) })}
      />
      <div className="settings-device">
        <label className="field">
          {t("osc.interface")}
          <select
            value={destination.interface ?? ""}
            disabled={off}
            onChange={(event) => set({ interface: event.target.value || null })}
          >
            <option value="">{t("settings.timecodeOptions.automatic")}</option>
            {interfaces.map((one) => (
              <option key={one.name} value={one.name}>
                {t("settings.timecodeOptions.interfaceOption", {
                  name: one.name,
                  address: one.address,
                })}
              </option>
            ))}
            {gone && destination.interface ? (
              <option value={destination.interface}>
                {t("settings.audio.notConnected", { name: destination.interface })}
              </option>
            ) : null}
          </select>
        </label>
        <button type="button" className="button" disabled={off} onClick={onRefresh}>
          {t("settings.audio.refresh")}
        </button>
      </div>
      <IntField
        label={t("osc.offset")}
        value={destination.offsetMs}
        min={-MAX_OFFSET_MS}
        max={MAX_OFFSET_MS}
        disabled={off}
        onSave={(offsetMs) => set({ offsetMs })}
      />
      <p className="settings-status">
        <span data-testid="osc-out-state">{t(`osc.state.${live?.state ?? "off"}`)}</span>
        {live ? (
          <span className="settings-status-detail">
            {t("osc.outCounts", { sent: live.sent, missed: live.missed })}
          </span>
        ) : null}
      </p>
      <button
        type="button"
        className="button"
        disabled={off}
        aria-label={t("osc.remove", { name: destination.name })}
        onClick={() =>
          save({ destinations: current().destinations.filter((_, at) => at !== index) })
        }
      >
        {t("osc.removeButton")}
      </button>
    </fieldset>
  );
}

function Listen(props: { off: boolean; interfaces: NetworkInterface[]; address: string | null }) {
  const { off, interfaces, address } = props;
  const { t } = useTranslation();
  const osc = useSettings((state) => state.settings.osc);
  const status = useEngineStatus((state) => state.status?.osc?.in ?? null);
  const { listen } = osc;
  const [refused, setRefused] = useState(false);
  const set = (patch: Partial<Osc["listen"]>) =>
    save({ listen: { ...current().listen, ...patch } });
  const heardByDestination = (host: string | null, port: number) =>
    host !== null && osc.destinations.some((one) => one.host === host && one.port === port);
  const gone =
    listen.interface !== null && !interfaces.some((one) => one.name === listen.interface);

  const checkPort = (text: string) => {
    const port = text.trim();
    if (!isPort(port)) return t("osc.portError");
    return heardByDestination(address, Number(port)) ? t("osc.listenSameAsDestination") : null;
  };
  const parseSenders = (text: string) =>
    text
      .split(",")
      .map((one) => one.trim())
      .filter(Boolean);
  const checkSenders = (text: string) =>
    parseSenders(text).every(isIpv4) ? null : t("osc.allowedError");

  return (
    <div className="settings-list">
      <label className="settings-check">
        <input
          type="checkbox"
          checked={listen.enabled}
          disabled={off}
          onChange={(event) => set({ enabled: event.target.checked })}
        />
        {t("osc.listen")}
      </label>
      <div className="settings-device">
        <label className="field">
          {t("osc.listenInterface")}
          <select
            value={listen.interface ?? ""}
            disabled={off}
            onChange={(event) => {
              const name = event.target.value || null;
              const next =
                name === null ? LOCAL : interfaces.find((one) => one.name === name)?.address;
              if (heardByDestination(next ?? null, listen.port)) {
                setRefused(true);
                return;
              }
              setRefused(false);
              set({ interface: name });
            }}
          >
            <option value="">{t("osc.thisComputerOnly")}</option>
            {interfaces.map((one) => (
              <option key={one.name} value={one.name}>
                {t("settings.timecodeOptions.interfaceOption", {
                  name: one.name,
                  address: one.address,
                })}
              </option>
            ))}
            {gone && listen.interface ? (
              <option value={listen.interface}>
                {t("settings.audio.notConnected", { name: listen.interface })}
              </option>
            ) : null}
          </select>
        </label>
      </div>
      {refused ? <span className="field-error">{t("osc.listenSameAsDestination")}</span> : null}
      <CommitField
        label={t("osc.listenPort")}
        value={String(listen.port)}
        disabled={off}
        check={checkPort}
        onCommit={(text) => set({ port: Number(text.trim()) })}
      />
      <CommitField
        label={t("osc.allowed")}
        className="settings-narrow"
        value={listen.allowed.join(", ")}
        disabled={off}
        check={checkSenders}
        saved={listen.allowed.every((one) => isIpv4(one.trim())) ? null : t("osc.allowedError")}
        onCommit={(text) => set({ allowed: [...new Set(parseSenders(text))] })}
      />
      <p className="settings-hint">{t("osc.allowedHint")}</p>
      <p className="settings-status">
        <span data-testid="osc-in-state">{t(`osc.state.${status?.state ?? "off"}`)}</span>
        {status ? (
          <>
            <span className="settings-status-detail">
              {t("osc.inCounts", { received: status.received, dropped: status.dropped })}
            </span>
            {status.lastCommand ? (
              <span className="settings-status-detail">
                {t("osc.lastCommand", { command: status.lastCommand })}
              </span>
            ) : null}
            {status.problem ? (
              <span className="settings-status-detail">
                {t(`osc.inProblems.${status.problem}`, { port: listen.port })}
              </span>
            ) : null}
          </>
        ) : null}
      </p>
    </div>
  );
}
