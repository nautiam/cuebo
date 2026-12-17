import type { AudioPort, OscStatusState } from "../backend/port";
import { useSettings } from "../settings/store";
import type { Transport } from "../transport/port";
import { currentVolumeDb, oscFromVolume, useLiveVolume } from "../transport/volume";

// A fader moved over OSC or by hand changes OUT on every step.
export const STATUS_EVERY_MS = 100;

function statusOf(transport: Transport): OscStatusState {
  const { status, driver } = transport.getState();
  return {
    playing: status === "playing",
    volume: oscFromVolume(currentVolumeDb()),
    chasing: driver === "chase",
  };
}

export function initStatus(transport: Transport, audio: AudioPort | null): () => void {
  if (!audio) return () => {};
  let sent: string | null = null;
  let sentAt = Number.NEGATIVE_INFINITY;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const send = () => {
    timer = undefined;
    const status = statusOf(transport);
    const text = JSON.stringify(status);
    if (text === sent) return;
    sent = text;
    sentAt = Date.now();
    audio.sendStatus(status).catch((reason) => {
      console.error("osc_send_status", reason);
      if (sent === text) sent = null;
    });
  };
  const changed = () => {
    if (timer !== undefined) return;
    const wait = sentAt + STATUS_EVERY_MS - Date.now();
    if (wait <= 0) send();
    else timer = setTimeout(send, wait);
  };
  const stops = [
    transport.subscribe(changed),
    useLiveVolume.subscribe(changed),
    useSettings.subscribe(changed),
  ];
  send();
  return () => {
    clearTimeout(timer);
    for (const stop of stops) stop();
  };
}
