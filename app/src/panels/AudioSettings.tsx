import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type { AudioDevice, ChannelSource, Settings } from "../backend/port";
import { useServices } from "../services";
import { updateSection, useSettings } from "../settings/store";
import { useEngineStatus } from "../transport/engineStatus";
import "./settings.css";

type Routes = Settings["audioOutput"]["routes"];

const SOURCES: ChannelSource[] = ["mute", "left", "right", "mono", "ltc"];

const PROBLEMS = {
  noDevice: "transport.noDevice",
  deviceOpen: "transport.deviceOpen",
  deviceLost: "transport.deviceLost",
  media: "transport.media",
} as const;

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
): ChannelSource[] {
  const channels = Math.min(device.channels, MAX_CHANNELS);
  const saved = routes[device.name];
  if (!saved) return defaultRouting(channels);
  return Array.from({ length: channels }, (_, index) => saved[index] ?? "mute");
}

export function AudioSettings() {
  const { t } = useTranslation();
  const { backend } = useServices();
  const { audio } = backend;
  const output = useSettings((state) => state.settings.audioOutput);
  const status = useEngineStatus((state) => state.status);
  const [devices, setDevices] = useState<AudioDevice[]>([]);

  const refresh = useCallback(async () => {
    if (!audio) return;
    try {
      setDevices(await audio.devices());
    } catch {
      setDevices([]);
    }
  }, [audio]);
  useEffect(() => void refresh(), [refresh]);

  const open = status?.device ?? null;
  const routing = open ? routingFor(output.routes, open) : [];
  const gone = output.device !== null && !devices.some((device) => device.name === output.device);

  const route = (channel: number, source: ChannelSource) => {
    if (!open) return;
    const next = routingFor(output.routes, open);
    next[channel] = source;
    void updateSection("audioOutput", { routes: { ...output.routes, [open.name]: next } });
  };
  const restore = () => {
    const routes = { ...output.routes };
    if (open) delete routes[open.name];
    void updateSection("audioOutput", { device: null, routes, volumeDb: 0 });
  };

  let line: { text: string; title?: string } | null = null;
  if (open) {
    line = {
      text: t("settings.audio.inUse", {
        name: open.name,
        channels: open.channels,
        rate: open.sampleRate,
      }),
    };
  } else if (status) {
    line = {
      text: t(PROBLEMS[status.problem?.code ?? "noDevice"]),
      title: status.problem?.message,
    };
  }

  return (
    <>
      {audio ? null : <p className="settings-hint">{t("transport.noEngine")}</p>}
      <div className="settings-list">
        <div className="settings-device">
          <label className="field">
            {t("settings.audio.device")}
            <select
              value={output.device ?? ""}
              disabled={!audio}
              onChange={(event) =>
                void updateSection("audioOutput", { device: event.target.value || null })
              }
            >
              <option value="">{t("settings.audio.systemDefault")}</option>
              {devices.map((device) => (
                <option key={device.name} value={device.name}>
                  {t("settings.audio.deviceOption", {
                    name: device.name,
                    channels: device.channels,
                  })}
                </option>
              ))}
              {gone && output.device ? (
                <option value={output.device}>
                  {t("settings.audio.notConnected", { name: output.device })}
                </option>
              ) : null}
            </select>
          </label>
          <button type="button" className="button" disabled={!audio} onClick={() => void refresh()}>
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
      </div>
      <button type="button" className="button settings-restore" disabled={!audio} onClick={restore}>
        {t("settings.restore")}
      </button>
    </>
  );
}
