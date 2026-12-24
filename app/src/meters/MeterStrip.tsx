import { memo, useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import type { ChannelSource } from "../backend/port";
import {
  type ChannelMeter,
  METER_FLOOR_DB,
  METER_TICKS_DB,
  METER_TOP_DB,
  meterFraction,
  resetClip,
  step,
} from "./levels";
import { useMeterFeed, useMeters } from "./useMeters";
import "./meters.css";

export interface MeterStripProps {
  slot: 1 | 2 | 3;
  /** What each channel plays, from the routing; a channel past the list is named by number. */
  routing: readonly ChannelSource[];
  /** The thin strip of the transport bar: no names, and only the channels that play something. */
  compact?: boolean;
}

const percent = (db: number) => `${(meterFraction(db) * 100).toFixed(2)}%`;
const shownDb = (db: number) =>
  String(Math.round(Math.min(METER_TOP_DB, Math.max(db, METER_FLOOR_DB))));

/**
 * A peak meter for each output channel of a slot. Only a change in the number of channels or in
 * `live` renders it again; the bars move on each animation frame through their elements.
 */
export const MeterStrip = memo(function MeterStrip({ slot, routing, compact }: MeterStripProps) {
  const { t } = useTranslation();
  useMeters();
  const count = useMeterFeed(
    (state) => state.slots.find((one) => one.slot === slot)?.peaks.length ?? -1,
  );
  const live = useMeterFeed((state) => state.slots.find((one) => one.slot === slot)?.live ?? false);
  const channels = count >= 0 ? count : routing.length;
  const shown = Array.from({ length: channels }, (_, channel) => channel).filter(
    (channel) => !compact || (routing[channel] ?? "mute") !== "mute",
  );
  const root = useRef<HTMLDivElement>(null);
  const meters = useRef<ChannelMeter[]>([]);
  // The highest peak of each channel in the reports since the last frame; none is read twice.
  const heard = useRef<number[] | null>(null);

  useEffect(() => {
    heard.current = null;
    return useMeterFeed.subscribe((state, before) => {
      if (state.seq === before.seq) return;
      const found = state.slots.find((one) => one.slot === slot);
      if (!found) return;
      const old = heard.current ?? [];
      const length = Math.max(old.length, found.peaks.length);
      heard.current = Array.from({ length }, (_, at) =>
        Math.max(old[at] ?? 0, found.peaks[at] ?? 0),
      );
    });
  }, [slot]);

  useEffect(() => {
    let frame = 0;
    const draw = (now: number) => {
      frame = requestAnimationFrame(draw);
      const found = heard.current;
      heard.current = null;
      // A frame with no new report counts as silence, so that the bars fall.
      const peaks = Array.from({ length: channels }, (_, at) => found?.[at] ?? 0);
      meters.current = step(meters.current, peaks, now);
      paint(root.current, meters.current);
    };
    frame = requestAnimationFrame(draw);
    return () => cancelAnimationFrame(frame);
  }, [channels]);

  const clear = (channel: number) => {
    meters.current = resetClip(meters.current, channel);
    paint(root.current, meters.current);
  };

  const name = (channel: number) => {
    const source = routing[channel];
    return source ? t(`meters.sources.${source}`) : t("settings.audio.channel", { n: channel + 1 });
  };

  return (
    // biome-ignore lint/a11y/useSemanticElements: a fieldset would bring a legend and a frame
    <div
      ref={root}
      className="meter-strip"
      data-compact={compact ? "true" : undefined}
      data-live={live ? "true" : "false"}
      data-testid={`meter-slot-${slot}`}
      role="group"
      aria-label={t("meters.slot", { n: slot })}
    >
      {live ? null : <span className="meter-no-device">{t("meters.noDevice")}</span>}
      {shown.map((channel) => (
        <div key={channel} className="meter-channel" data-channel={channel}>
          {compact ? null : <span className="meter-name">{name(channel)}</span>}
          {/* biome-ignore lint/a11y/useSemanticElements: <meter> cannot hold the peak mark and the scale */}
          <div
            className="meter-column"
            role="meter"
            aria-label={t("meters.channel", { n: channel + 1, name: name(channel) })}
            aria-valuemin={METER_FLOOR_DB}
            aria-valuemax={METER_TOP_DB}
            aria-valuenow={METER_FLOOR_DB}
          >
            {METER_TICKS_DB.map((db) => (
              <span key={db} className="meter-tick" style={{ left: percent(db) }} />
            ))}
            <span className="meter-bar" />
            <span className="meter-hold" />
          </div>
          <button
            type="button"
            className="meter-clip"
            aria-label={t("meters.clip", { n: channel + 1 })}
            title={t("meters.clip", { n: channel + 1 })}
            onClick={() => clear(channel)}
          />
        </div>
      ))}
    </div>
  );
});

function paint(root: HTMLElement | null, meters: readonly ChannelMeter[]): void {
  if (!root) return;
  root.querySelectorAll<HTMLElement>(".meter-channel").forEach((element) => {
    const meter = meters[Number(element.dataset.channel)];
    if (!meter) return;
    const column = element.querySelector<HTMLElement>(".meter-column");
    const bar = element.querySelector<HTMLElement>(".meter-bar");
    const hold = element.querySelector<HTMLElement>(".meter-hold");
    const clip = element.querySelector<HTMLElement>(".meter-clip");
    if (bar) bar.style.width = percent(meter.level);
    if (hold) {
      hold.style.left = percent(meter.hold);
      hold.hidden = !(meter.hold > METER_FLOOR_DB);
    }
    const now = shownDb(meter.level);
    if (column && column.getAttribute("aria-valuenow") !== now) {
      column.setAttribute("aria-valuenow", now);
    }
    if (clip) clip.dataset.clipped = meter.clipped ? "true" : "false";
  });
}
