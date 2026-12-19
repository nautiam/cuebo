import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  type AudioDevice,
  type AudioPort,
  type BackendError,
  CACHE_CAP_GB,
  type CacheCleared,
  type ChannelSource,
  DEFAULT_LTC_SLOT,
  type EngineStatus,
  errorText,
  LTC_SLOT_COUNT,
  type LtcSlotSetting,
  MAX_LTC_DELAY_MS,
  type MusicSlotStatus,
  namesDevice,
  type Settings,
} from "../backend/port";
import { MeterStrip } from "../meters/MeterStrip";
import { useServices } from "../services";
import { updateSection, useSettings } from "../settings/store";
import { askBeforeLtcChange, askBeforeSlotMusicChange, type SlotChange } from "../show/showMode";
import { useDeviceGoneKey } from "../transport/deviceGone";
import { useEngineStatus } from "../transport/engineStatus";
import { useTransportState } from "../transport/hooks";
import { resetLiveVolume } from "../transport/volume";
import { IntField } from "./IntField";
import "./settings.css";

type Routes = Settings["audioOutput"]["routes"];

const SOURCES: ChannelSource[] = ["mute", "left", "right", "mono", "ltc"];

const PROBLEMS = {
  noDevice: "transport.noDevice",
  deviceOpen: "transport.deviceOpen",
  media: "transport.media",
  cache: "transport.cache",
} as const;

/** A listed device by its id where it has one: a label can pass to another device. */
const optionValue = (device: AudioDevice) => device.id ?? device.name;

/** What a choice saves; nothing for the entry of a device not listed, which is chosen already. */
function choice(devices: AudioDevice[], value: string) {
  if (value === "") return { device: null, deviceId: undefined };
  const device = devices.find((one) => optionValue(one) === value);
  return device && { device: device.name, deviceId: device.id };
}

/** What a device plays when nothing is saved for it. */
export function defaultRouting(channels: number): ChannelSource[] {
  if (channels === 1) return ["mono"];
  return Array.from({ length: channels }, (_, index) =>
    index === 0 ? "left" : index === 1 ? "right" : "mute",
  );
}

/** The engine's MAX_CHANNELS: channels past it are never played. */
export const MAX_CHANNELS = 64;

/**
 * One source per usable channel of `device`, as the engine plays it: the default routing when
 * nothing is saved for the device, otherwise what is saved, with Mute where the list stops.
 */
export function routingFor(
  routes: Routes,
  device: { name: string; channels: number },
  name = device.name,
): ChannelSource[] {
  const channels = Math.min(device.channels, MAX_CHANNELS);
  const saved = routes[name];
  if (!saved) return defaultRouting(channels);
  return Array.from({ length: channels }, (_, index) => saved[index] ?? "mute");
}

/** A twin back under another label keeps the routing saved for the name chosen, as in the shell. */
export function musicRouteName(open: { name: string }, slot: MusicSlotStatus | undefined): string {
  return slot?.wanted ?? open.name;
}

/** What a slot 2 or 3 channel plays: LTC where it is saved, Mute everywhere else. */
export function ltcRoutingFor(routes: Routes, name: string, channels: number): ChannelSource[] {
  const saved = routes[name];
  return Array.from({ length: channels }, (_, index) =>
    saved?.[index] === "ltc" ? "ltc" : "mute",
  );
}

export function slotRoutingFor(
  routes: Routes,
  slot: Pick<LtcSlotSetting, "music">,
  name: string,
  channels: number,
): ChannelSource[] {
  if (!slot.music) return ltcRoutingFor(routes, name, channels);
  const saved = routes[name];
  return Array.from({ length: channels }, (_, index) => saved?.[index] ?? "mute");
}

const LTC_SOURCES: ChannelSource[] = ["mute", "ltc"];
export const carriesMusic = (source: ChannelSource) =>
  source === "left" || source === "right" || source === "mono";

// A slot on slot 1's device plays nothing of its own: routes are kept by device name, so LTC
// there is LTC in slot 1's own table.
export function goneWithLtc(
  status: EngineStatus | null,
  output: Settings["audioOutput"],
  lastOpen: string | null = null,
): boolean {
  const slot = status?.musicSlot;
  const name = status?.device
    ? musicRouteName(status.device, slot)
    : (slot?.wanted ?? output.device ?? lastOpen);
  if (!name) return false;
  const channels = slot?.lastChannels ?? status?.device?.channels ?? MAX_CHANNELS;
  return routingFor(output.routes, { name, channels }).includes("ltc");
}

export function AudioSettings() {
  const { t } = useTranslation();
  const { backend } = useServices();
  const { audio } = backend;
  const output = useSettings((state) => state.settings.audioOutput);
  const status = useEngineStatus((state) => state.status);
  const lastOpen = useEngineStatus((state) => state.lastOpen);
  const goneKey = useDeviceGoneKey(goneWithLtc(status, output, lastOpen));
  const [devices, setDevices] = useState<AudioDevice[]>([]);

  const refresh = useCallback(async () => {
    if (!audio) return;
    try {
      setDevices(await audio.devices());
    } catch {
      setDevices([]);
    }
  }, [audio]);
  const slotState = status?.musicSlot?.state;
  // Read again when slot 1's device goes or comes back, so the list agrees with the line below.
  // biome-ignore lint/correctness/useExhaustiveDependencies: slotState is the trigger
  useEffect(() => void refresh(), [refresh, slotState]);

  const open = status?.device ?? null;
  const routeName = open ? musicRouteName(open, status?.musicSlot) : null;
  const routing = open && routeName !== null ? routingFor(output.routes, open, routeName) : [];
  const chosen = devices.find((device) => namesDevice(output, device));
  // Saved by name alone, it is offered apart: picking its listed entry is then a change, which
  // saves the id.
  const byName = chosen?.id !== undefined && output.deviceId === undefined;
  // A twin back under another label is the device chosen, open, and listed under that label.
  const openAs =
    open &&
    status?.musicSlot?.state === "running" &&
    !status.musicSlot.standIn &&
    status.musicSlot.wanted === output.device
      ? open
      : null;

  const route = (channel: number, source: ChannelSource) => {
    if (!open || routeName === null) return;
    const next = routingFor(output.routes, open, routeName);
    next[channel] = source;
    void updateSection("audioOutput", { routes: { ...output.routes, [routeName]: next } });
  };
  const restore = () => {
    const routes = { ...output.routes };
    if (routeName !== null) delete routes[routeName];
    void updateSection("audioOutput", { device: null, deviceId: undefined, routes, volumeDb: 0 });
    // A level OSC set and the file does not have yet would win over the restored 0.
    resetLiveVolume();
    // With the file at 0 dB already the shell sees no change and would leave OSC's level on.
    const { ltc } = useSettings.getState().settings.timecode;
    audio?.setLevels({ volumeDb: 0, ltcLevelDb: ltc.levelDb, ltcMuted: ltc.muted });
  };

  const slot = status?.musicSlot;
  let line: { text: string; title?: string } | null = null;
  if (slot && slot.state !== "running") {
    // System default never waits by name: with no device it is noDevice.
    const text =
      slot.state === "connecting"
        ? t("settings.audio.waiting.connecting", {
            name: slot.wanted ?? t("settings.audio.systemDefault"),
          })
        : slot.state === "notConnected" && slot.wanted !== null
          ? t("settings.audio.waiting.notConnected", { name: slot.wanted })
          : t(`settings.audio.waiting.${slot.state === "notConnected" ? "noDevice" : slot.state}`);
    line = { text, title: status?.problem?.message };
  } else if (open && slot?.standIn) {
    line = {
      text: t("settings.audio.standIn", {
        wanted: slot.wanted ?? output.device,
        name: open.name,
        channels: open.channels,
        rate: open.sampleRate,
      }),
    };
  } else if (open) {
    line = {
      text: t("settings.audio.inUse", {
        name: open.name,
        channels: open.channels,
        rate: open.sampleRate,
      }),
    };
  } else if (status) {
    const code = status.problem?.code ?? "noDevice";
    line = {
      text: t(code === "deviceLost" ? goneKey : PROBLEMS[code]),
      title: status.problem?.message,
    };
  }

  return (
    <>
      {audio ? null : <p className="settings-hint">{t("transport.noEngine")}</p>}
      <div className="settings-list">
        <fieldset className="settings-choices">
          <legend>{t("settings.audio.slot", { n: 1 })}</legend>
          <div className="settings-device">
            <label className="field">
              {t("settings.audio.device")}
              <select
                value={chosen && !byName ? optionValue(chosen) : (output.device ?? "")}
                disabled={!audio}
                onChange={(event) => {
                  const picked = choice(devices, event.target.value);
                  if (picked) void updateSection("audioOutput", picked);
                }}
              >
                <option value="">{t("settings.audio.systemDefault")}</option>
                {devices.map((device) => (
                  <option key={optionValue(device)} value={optionValue(device)}>
                    {t("settings.audio.deviceOption", {
                      name: device.name,
                      channels: device.channels,
                    })}
                  </option>
                ))}
                {output.device && (!chosen || byName) ? (
                  <option value={output.device}>
                    {byName
                      ? t("settings.audio.byName", { name: output.device })
                      : openAs
                        ? t("settings.audio.deviceOption", {
                            name: output.device,
                            channels: openAs.channels,
                          })
                        : t("settings.audio.notConnected", { name: output.device })}
                  </option>
                ) : null}
              </select>
            </label>
            <button
              type="button"
              className="button"
              disabled={!audio}
              onClick={() => void refresh()}
            >
              {t("settings.audio.refresh")}
            </button>
          </div>
          {line ? (
            <p className="settings-status" title={line.title}>
              {line.text}
            </p>
          ) : null}
          {open ? (
            <fieldset className="settings-choices settings-routing">
              <legend>{t("settings.audio.routing")}</legend>
              {routing.map((source, channel) => {
                const name = t("settings.audio.channel", { n: channel + 1 });
                return (
                  // biome-ignore lint/suspicious/noArrayIndexKey: a row is the channel number
                  <label key={channel} className="settings-route">
                    <span>{name}</span>
                    <select
                      aria-label={name}
                      value={source}
                      onChange={(event) => route(channel, event.target.value as ChannelSource)}
                    >
                      {SOURCES.map((option) => (
                        <option key={option} value={option}>
                          {t(`settings.audio.sources.${option}`)}
                        </option>
                      ))}
                    </select>
                  </label>
                );
              })}
              {open.channels > MAX_CHANNELS ? (
                <p className="settings-hint">
                  {t("settings.audio.tooManyChannels", { max: MAX_CHANNELS })}
                </p>
              ) : null}
            </fieldset>
          ) : null}
          <MeterStrip slot={1} routing={open ? routing : defaultRouting(2)} />
        </fieldset>
        {Array.from({ length: LTC_SLOT_COUNT }, (_, index) => (
          <LtcSlot
            // biome-ignore lint/suspicious/noArrayIndexKey: a slot is its place
            key={index}
            index={index}
            devices={devices}
            disabled={!audio}
          />
        ))}
        {status?.outputDelayMs ? (
          <p className="settings-hint" data-testid="output-delay">
            {t("settings.audio.outputDelay", { ms: status.outputDelayMs })}
          </p>
        ) : null}
        <LongTrackCache audio={audio} />
      </div>
      <button type="button" className="button settings-restore" disabled={!audio} onClick={restore}>
        {t("settings.restore")}
      </button>
    </>
  );
}

/** Slot 2 or 3 (`index` 0 or 1): a device that plays LTC, and the music when asked to. */
function LtcSlot(props: { index: number; devices: AudioDevice[]; disabled: boolean }) {
  const { index, devices, disabled } = props;
  const { t } = useTranslation();
  const n = index + 2;
  const output = useSettings((state) => state.settings.audioOutput);
  const info = useEngineStatus((state) => state.status?.ltcSlots?.[index] ?? null);
  const delayMs = useEngineStatus((state) => state.status?.outputDelayMs ?? 0);
  const playing = useTransportState().status === "playing";
  const slot = output.ltcSlots[index] ?? DEFAULT_LTC_SLOT;
  const listed = devices.find((device) => namesDevice(slot, device));
  const byName = listed?.id !== undefined && slot.deviceId === undefined;
  const same = info?.state === "sameAsMusic";
  // A lost device keeps its table: the channels it had are what is shown.
  const channels = Math.min(
    info?.device?.channels ?? info?.lastChannels ?? listed?.channels ?? 0,
    MAX_CHANNELS,
  );
  // One device cannot serve two LTC slots: the other slot's device is offered but not taken.
  const otherIndex = index === 0 ? 1 : 0;
  const other = output.ltcSlots[otherIndex];
  const taken = (device: AudioDevice) =>
    other !== undefined && other.device !== null && namesDevice(other, device);

  // In Show Mode while playing the person confirms first; the music is not touched either way.
  const commit = async (
    change: (current: Settings["audioOutput"]) => Partial<Settings["audioOutput"]>,
    ask = askBeforeLtcChange,
  ) => {
    if (!(await ask())) return;
    await updateSection("audioOutput", change(useSettings.getState().settings.audioOutput));
  };
  const music = useEngineStatus((state) => state.status?.device ?? null);
  const musicSlot = useEngineStatus((state) => state.status?.musicSlot);
  // The engine opens no device of its own for a slot on slot 1's device: slot 1 plays there.
  const playsMusic = (next: LtcSlotSetting, routes: Routes) => {
    const name = next.device;
    if (!next.enabled || !next.music || name === null) return false;
    if (name === slot.device ? same : name === music?.name) return false;
    const width =
      name === slot.device
        ? channels
        : Math.min(devices.find((device) => device.name === name)?.channels ?? 0, MAX_CHANNELS);
    return slotRoutingFor(routes, next, name, width).some(carriesMusic);
  };
  // A change asks about the music when the slot plays music before or after it.
  const askBeforeChange = (
    change: SlotChange,
    patch: Partial<LtcSlotSetting>,
    routes = output.routes,
  ) => {
    const before = playsMusic(slot, output.routes);
    const after = playsMusic({ ...slot, ...patch }, routes);
    if (!before && !after) return change === "music" ? async () => true : askBeforeLtcChange;
    const kind =
      change !== "device" ? change : !after ? "deviceOff" : !before ? "deviceOn" : change;
    return () => askBeforeSlotMusicChange(kind);
  };
  const setSlot = (patch: Partial<LtcSlotSetting>, ask: () => Promise<boolean>) =>
    commit(
      (current) => ({
        ltcSlots: current.ltcSlots.map((one, at) => (at === index ? { ...one, ...patch } : one)),
      }),
      ask,
    );
  const route = (channel: number, source: ChannelSource) => {
    const name = slot.device;
    if (!name) return;
    const routed = (routes: Routes): Routes => {
      // What is saved for the other channels stays, even what only music would play.
      const next = slotRoutingFor(routes, { music: true }, name, channels);
      next[channel] = source;
      return { ...routes, [name]: next };
    };
    void commit(
      (current) => ({ routes: routed(current.routes) }),
      askBeforeChange("channel", {}, routed(output.routes)),
    );
  };

  let text: string | null = null;
  if (same && musicSlot?.standIn && music && !namesDevice(slot, music)) {
    text = t("settings.audio.slotStatus.sameStandIn", { name: music.name });
  } else if (same) text = t("settings.audio.slotStatus.same");
  else if (info?.state === "running" && info.device && info.standIn) {
    text = t("settings.audio.slotStatus.standIn", {
      wanted: slot.device,
      name: info.device.name,
      channels: info.device.channels,
    });
  } else if (info?.state === "running" && info.device) {
    text = t("settings.audio.slotStatus.connected", { channels: info.device.channels });
  } else if (info?.state === "failed") {
    text = t("settings.audio.slotStatus.failed");
  } else if (info?.state === "lost") {
    text =
      info.lastChannels === null
        ? t("settings.audio.slotStatus.lostUnknown")
        : t("settings.audio.slotStatus.lost", { channels: info.lastChannels });
  } else if (slot.device === null) text = t("settings.audio.slotStatus.none");

  const routing =
    slot.device && !same ? slotRoutingFor(output.routes, slot, slot.device, channels) : [];
  const sources = slot.music ? SOURCES : LTC_SOURCES;
  const noMusic = slot.enabled && slot.music && routing.length > 0 && !routing.some(carriesMusic);
  // Running, or on slot 1's open device: the device chosen is open, maybe under another label.
  const openChannels =
    info?.state === "running" && info.device && !info.standIn
      ? info.device.channels
      : same && music && !musicSlot?.standIn
        ? music.channels
        : null;
  // On the device of slot 1 the slot plays what slot 1 routes there, and its meter says so.
  const metered = same
    ? music
      ? routingFor(output.routes, music, musicRouteName(music, musicSlot))
      : []
    : routing;

  return (
    <fieldset className="settings-choices">
      <legend>{t("settings.audio.slot", { n })}</legend>
      <label className="settings-check">
        <input
          type="checkbox"
          aria-label={t("settings.audio.slotUse", { n })}
          checked={slot.enabled}
          disabled={disabled}
          onChange={(event) =>
            void setSlot(
              { enabled: event.target.checked },
              askBeforeChange("enabled", { enabled: event.target.checked }),
            )
          }
        />
        {t("settings.audio.slotUse", { n })}
      </label>
      <label className="settings-check">
        <input
          type="checkbox"
          aria-label={t("settings.audio.slotMusicOn", { n })}
          checked={slot.music}
          disabled={disabled}
          onChange={(event) =>
            void setSlot(
              { music: event.target.checked },
              askBeforeChange("music", { music: event.target.checked }),
            )
          }
        />
        {t("settings.audio.slotMusic")}
      </label>
      <label className="field">
        {t("settings.audio.slotDevice", { n })}
        <select
          value={listed && !byName ? optionValue(listed) : (slot.device ?? "")}
          disabled={disabled}
          onChange={(event) => {
            const picked = choice(devices, event.target.value);
            if (picked) void setSlot(picked, askBeforeChange("device", picked));
          }}
        >
          <option value="">{t("settings.audio.slotNone")}</option>
          {devices.map((device) =>
            taken(device) ? (
              <option key={optionValue(device)} value={optionValue(device)} disabled>
                {t("settings.audio.slotTaken", { name: device.name, n: otherIndex + 2 })}
              </option>
            ) : (
              <option key={optionValue(device)} value={optionValue(device)}>
                {t("settings.audio.deviceOption", {
                  name: device.name,
                  channels: device.channels,
                })}
              </option>
            ),
          )}
          {slot.device && (!listed || byName) ? (
            <option value={slot.device}>
              {byName
                ? t("settings.audio.byName", { name: slot.device })
                : openChannels !== null
                  ? t("settings.audio.deviceOption", { name: slot.device, channels: openChannels })
                  : t("settings.audio.notConnected", { name: slot.device })}
            </option>
          ) : null}
        </select>
      </label>
      {text ? (
        <p className="settings-status" data-testid={`slot-${n}-status`}>
          {text}
        </p>
      ) : null}
      {slot.music && info?.behind ? (
        <p className="settings-status" data-testid={`slot-${n}-behind`}>
          {playing
            ? t("settings.audio.slotStatus.behindPlaying", { n, ms: delayMs })
            : t("settings.audio.slotStatus.behind")}
        </p>
      ) : null}
      {noMusic ? (
        <p className="settings-status" data-testid={`slot-${n}-no-music`}>
          {t("settings.audio.slotStatus.noMusic", { n })}
        </p>
      ) : null}
      {slot.music && info?.joining ? (
        <p className="settings-status" data-testid={`slot-${n}-joining`}>
          {t("settings.audio.slotStatus.joining", { n })}
        </p>
      ) : null}
      {routing.map((source, channel) => {
        const name = t("settings.audio.slotChannel", { n, channel: channel + 1 });
        return (
          // biome-ignore lint/suspicious/noArrayIndexKey: a row is the channel number
          <label key={channel} className="settings-route">
            <span>{t("settings.audio.channel", { n: channel + 1 })}</span>
            <select
              aria-label={name}
              value={source}
              disabled={disabled}
              onChange={(event) => route(channel, event.target.value as ChannelSource)}
            >
              {sources.map((option) => (
                <option key={option} value={option}>
                  {t(`settings.audio.sources.${option}`)}
                </option>
              ))}
            </select>
          </label>
        );
      })}
      {slot.enabled ? <MeterStrip slot={n as 2 | 3} routing={metered} /> : null}
      <IntField
        label={t("settings.audio.slotDelay", { n })}
        value={slot.delayMs}
        min={-MAX_LTC_DELAY_MS}
        max={MAX_LTC_DELAY_MS}
        disabled={disabled}
        onSave={(delayMs) => void setSlot({ delayMs }, askBeforeChange("delay", { delayMs }))}
      />
    </fieldset>
  );
}

const BYTE_UNITS = ["B", "KB", "MB", "GB", "TB"] as const;

/** In units of 1024, as the cache limit is: one decimal below ten, none above. */
export function formatBytes(bytes: number, language: string): string {
  let unit = 0;
  let value = bytes;
  const digitsOf = (at: number) => (unit > 0 && at < 10 ? 1 : 0);
  const rounded = (at: number) => Math.round(at * 10 ** digitsOf(at)) / 10 ** digitsOf(at);
  // Rounded first, so 1023.95 KB reads as 1 MB rather than 1,024 KB.
  while (rounded(value) >= 1024 && unit < BYTE_UNITS.length - 1) {
    value /= 1024;
    unit += 1;
  }
  const digits = digitsOf(value);
  const number = new Intl.NumberFormat(language, { maximumFractionDigits: digits }).format(value);
  return `${number} ${BYTE_UNITS[unit]}`;
}

function clearedKey({ removedBytes, keptBytes, failed }: CacheCleared): string {
  // Nothing measured in a failed clear is a folder that could not be read: no size is told.
  if (failed && keptBytes === 0) return removedBytes > 0 ? "cachePartlyUnknown" : "cacheFailed";
  if (failed) return removedBytes > 0 ? "cachePartly" : "cacheNoneRemoved";
  if (removedBytes > 0) return keptBytes > 0 ? "cacheRemovedKept" : "cacheRemoved";
  return keptBytes > 0 ? "cacheNothingToRemove" : "cacheEmpty";
}

function LongTrackCache({ audio }: { audio: AudioPort | null }) {
  const { t, i18n } = useTranslation();
  const cap = useSettings((state) => state.settings.audioOutput.cacheCapGb);
  const [busy, setBusy] = useState(false);
  const [told, setTold] = useState<{ text: string; failed: boolean; why?: string } | null>(null);
  const clear = async () => {
    if (!audio) return;
    setBusy(true);
    try {
      const cleared = await audio.clearCache();
      const size = formatBytes(cleared.removedBytes, i18n.language);
      const kept = formatBytes(cleared.keptBytes, i18n.language);
      const key = clearedKey(cleared);
      const text = t(`settings.audio.${key}`, { size, kept });
      setTold({
        text: key === "cacheFailed" ? `${text} ${cleared.failed}` : text,
        failed: cleared.failed !== null,
        why: cleared.failed ?? undefined,
      });
    } catch (error) {
      const text = errorText(error as BackendError, t("settings.audio.cacheFailed"));
      setTold({ text, failed: true });
    } finally {
      setBusy(false);
    }
  };
  return (
    <fieldset className="settings-choices">
      <legend>{t("settings.audio.cache")}</legend>
      <p className="settings-hint">{t("settings.audio.cacheHint")}</p>
      <IntField
        label={t("settings.audio.cacheCap")}
        value={cap}
        min={CACHE_CAP_GB.min}
        max={CACHE_CAP_GB.max}
        disabled={!audio}
        onSave={(cacheCapGb) => void updateSection("audioOutput", { cacheCapGb })}
      />
      <button
        type="button"
        className="button"
        disabled={!audio || busy}
        onClick={() => void clear()}
      >
        {t("settings.audio.clearCache")}
      </button>
      {told ? (
        <p
          className={told.failed ? "settings-status settings-status-failed" : "settings-status"}
          role="status"
          title={told.why}
        >
          {told.text}
        </p>
      ) : null}
    </fieldset>
  );
}
