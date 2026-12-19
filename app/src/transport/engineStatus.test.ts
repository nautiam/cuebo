import { expect, test } from "vitest";
import type { AudioPort, EngineStatus } from "../backend/port";
import { initEngineStatus, useEngineStatus } from "./engineStatus";

const OPEN: EngineStatus = {
  device: { name: "Speakers", channels: 2, sampleRate: 48000 },
  problem: null,
  mtc: { state: "off", message: null },
  artnet: { state: "off", message: null },
  virtualMidi: true,
  timecodeIn: { state: "off", rate: null, timecode: null, problem: null, otherTrackId: null },
  musicSlot: { state: "running", wanted: null, lastChannels: 2 },
};
const GONE: EngineStatus = {
  ...OPEN,
  device: null,
  musicSlot: { state: "noDevice", wanted: null, lastChannels: 2 },
};

function engine(first: EngineStatus | null = null) {
  let tell: (status: EngineStatus) => void = () => {};
  const audio = {
    status: () => (first ? Promise.resolve(first) : new Promise<EngineStatus>(() => {})),
    onStatus: (handler: (status: EngineStatus) => void) => {
      tell = handler;
      return () => {};
    },
  } as unknown as AudioPort;
  return { stop: initEngineStatus(audio), tell: (status: EngineStatus) => tell(status) };
}

const lastOpen = () => useEngineStatus.getState().lastOpen;

test("the device System default last opened stays known while none is, until the engine starts again", () => {
  const { stop, tell } = engine();
  tell(OPEN);
  tell(GONE);
  expect(useEngineStatus.getState().status?.device).toBeNull();
  expect(lastOpen()).toBe("Speakers");
  stop();
  initEngineStatus(null);
  expect(lastOpen()).toBeNull();
});

test("a device chosen by name leaves no device for System default to have opened", () => {
  const { tell } = engine();
  tell({
    ...OPEN,
    device: { name: "Old DAC", channels: 2, sampleRate: 48000 },
    musicSlot: { state: "running", wanted: "Old DAC", lastChannels: 2 },
  });
  tell(GONE);
  expect(lastOpen()).toBeNull();
});

test("the engine's first answer tells the device open too", async () => {
  engine(OPEN);
  await Promise.resolve();
  expect(lastOpen()).toBe("Speakers");
});

test("a device chosen by name that never opened keeps the one System default last opened", () => {
  const { tell } = engine();
  tell(OPEN);
  tell(GONE);
  tell({ ...GONE, musicSlot: { state: "notConnected", wanted: "Old DAC", lastChannels: 2 } });
  tell(GONE);
  expect(lastOpen()).toBe("Speakers");
});
