import { useSyncExternalStore } from "react";
import { useServices } from "../services";
import type { TransportState } from "./port";

// Shared by the bar and Audio settings so their wording cannot drift.
export function deviceGoneKey(status: TransportState["status"]) {
  return status === "playing" || status === "starting"
    ? "transport.deviceGonePlaying"
    : "transport.deviceGoneStopped";
}

// Only the key, not the whole state: the playhead moves every frame while playing.
export function useDeviceGoneKey() {
  const { transport } = useServices();
  return useSyncExternalStore(transport.subscribe, () =>
    deviceGoneKey(transport.getState().status),
  );
}
