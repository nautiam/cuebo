import { act, renderHook } from "@testing-library/react";
import type { ReactNode } from "react";
import { expect, test } from "vitest";
import en from "../i18n/en.json";
import vi from "../i18n/vi.json";
import { type Services, ServicesProvider } from "../services";
import { deviceGoneKey, useDeviceGoneKey } from "./deviceGone";
import type { Transport, TransportState } from "./port";

test.each([
  ["stopped", "transport.deviceGoneStopped"],
  ["paused", "transport.deviceGoneStopped"],
  ["starting", "transport.deviceGonePlaying"],
  ["playing", "transport.deviceGonePlaying"],
] as const)("a lost device while %s says %s", (status, key) => {
  expect(deviceGoneKey(status)).toBe(key);
});

test("the wording hook renders again only when the wording changes, not on each tick", () => {
  let state: TransportState = {
    status: "playing",
    trackId: "a",
    positionSamples: 0,
    sampleRate: 48000,
    engine: "none",
    driver: "app",
  };
  const listeners = new Set<() => void>();
  const set = (change: Partial<TransportState>) => {
    state = { ...state, ...change };
    for (const listener of listeners) listener();
  };
  const transport = {
    getState: () => state,
    subscribe: (listener: () => void) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  } as unknown as Transport;
  const wrapper = ({ children }: { children: ReactNode }) => (
    <ServicesProvider value={{ transport } as Services}>{children}</ServicesProvider>
  );
  let renders = 0;
  const { result } = renderHook(
    () => {
      renders += 1;
      return useDeviceGoneKey();
    },
    { wrapper },
  );
  expect(result.current).toBe("transport.deviceGonePlaying");
  const before = renders;
  for (const positionSamples of [480, 960, 1440]) act(() => set({ positionSamples }));
  expect(renders).toBe(before);
  act(() => set({ status: "paused" }));
  expect(result.current).toBe("transport.deviceGoneStopped");
  expect(renders).toBe(before + 1);
});

// Stopped, a device found again opens by itself, even while it is still connecting.
test("the stopped wording waits for the device in both languages, it does not ask to plug it in", () => {
  expect(en.transport.deviceGoneStopped).toBe(
    "Audio device disconnected: press Play once it is back",
  );
  expect(vi.transport.deviceGoneStopped).toBe(
    "Thiết bị âm thanh đã ngắt: bấm Phát khi thiết bị trở lại",
  );
});
