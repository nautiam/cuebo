import { act, screen, waitFor, within } from "@testing-library/react";
import { expect, test } from "vitest";
import { MemoryBackend } from "../backend/memory";
import {
  type AudioDevice,
  type AudioPort,
  type ChannelSource,
  DEFAULT_LTC_SLOT,
  DEFAULT_SETTINGS,
  type EngineLevels,
  type EngineStatus,
  type Settings,
} from "../backend/port";
import { updateSection, useSettings } from "../settings/store";
import { openApp, sampleProject, startApp } from "../test/app";
import { shellLevels } from "../test/shell";
import { createEngineTransport } from "../transport/engine";
import { useEngineStatus } from "../transport/engineStatus";
import { setVolumeFromOsc } from "../transport/volume";
import { defaultRouting, goneWithLtc, routingFor } from "./AudioSettings";

const SCARLETT = { name: "Scarlett 4i4", channels: 4, sampleRate: 48000 };
const RUNNING: EngineStatus = {
  device: SCARLETT,
  problem: null,
  mtc: { state: "off", message: null },
  artnet: { state: "off", message: null },
  virtualMidi: true,
  timecodeIn: { state: "off", rate: null, timecode: null, problem: null, otherTrackId: null },
};

class EngineBackend extends MemoryBackend {
  deviceList: AudioDevice[] = [
    { name: "Speakers", channels: 2, isDefault: true },
    { name: "Scarlett 4i4", channels: 4, isDefault: false },
  ];
  asked = 0;
  failDevices = false;
  levels: EngineLevels[] = [];
  /** Sends the file's levels on a save, as the shell does. */
  shell = false;
  override readonly audio: AudioPort = {
    devices: async () => {
      this.asked += 1;
      if (this.failDevices) throw { code: "io", message: "no host" };
      return this.deviceList;
    },
    midiPorts: async () => [],
    networkInterfaces: async () => [],
    status: () => new Promise<EngineStatus>(() => {}),
    onStatus: () => () => {},
    onTransport: () => () => {},
    load: () => {},
    retime: () => {},
    play: () => {},
    pause: () => {},
    seek: () => {},
    setReturnToStart: () => {},
    setLevels: (levels) => {
      this.levels.push(levels);
    },
    setNext: () => {},
    inputDevices: async () => [],
    midiInputPorts: async () => [],
    stopChasing: () => {},
    setOscEvents: async () => ({ refused: 0 }),
    onOscCommand: () => () => {},
    setTracks: () => {},
    setLoop: async () => {},
    sendLoopState: async () => {},
    sendStatus: async () => {},
    watchMeters: async () => {},
    onMeters: () => () => {},
    clearCache: async () => ({ removedBytes: 0, keptBytes: 0, failed: null }),
    setSlotMix: async () => {},
  };

  override async saveSettings(settings: Settings): Promise<void> {
    const heard = this.shell ? shellLevels(await this.loadSettings(), settings) : null;
    await super.saveSettings(settings);
    if (heard) this.levels.push(heard);
  }
}

async function openAudio(
  backend: MemoryBackend = new EngineBackend(),
  status: EngineStatus | null = RUNNING,
  audioOutput: Partial<Settings["audioOutput"]> = {},
) {
  await backend.saveSettings({
    ...structuredClone(DEFAULT_SETTINGS),
    audioOutput: { ...DEFAULT_SETTINGS.audioOutput, ...audioOutput },
  });
  const app = await startApp(backend);
  act(() => useEngineStatus.setState({ status }));
  await app.user.keyboard("{Control>},{/Control}");
  const dialog = within(await screen.findByRole("dialog", { name: "Settings" }));
  await app.user.click(dialog.getByRole("tab", { name: "Audio Output" }));
  return { ...app, dialog };
}

const deviceSelect = (dialog: ReturnType<typeof within>) =>
  dialog.getByRole("combobox", { name: "Output device" }) as HTMLSelectElement;
const optionTexts = (select: HTMLSelectElement) =>
  [...select.options].map((option) => option.textContent);
const saved = () => useSettings.getState().settings.audioOutput;

test("default routing: mono on one channel, left and right on two, the rest muted", () => {
  expect(defaultRouting(0)).toEqual([]);
  expect(defaultRouting(1)).toEqual(["mono"]);
  expect(defaultRouting(2)).toEqual(["left", "right"]);
  expect(defaultRouting(4)).toEqual(["left", "right", "mute", "mute"]);
});

test("routing for a device fills what the saved list lacks and cuts what it has too many of", () => {
  const device = { name: "A", channels: 4 };
  expect(routingFor({}, device)).toEqual(["left", "right", "mute", "mute"]);
  // A saved list is padded with Mute, as the engine plays it.
  expect(routingFor({ A: ["ltc"] }, device)).toEqual(["ltc", "mute", "mute", "mute"]);
  expect(routingFor({ A: ["ltc", "ltc", "ltc", "ltc", "mono", "mono"] }, device)).toEqual([
    "ltc",
    "ltc",
    "ltc",
    "ltc",
  ]);
  expect(routingFor({ B: ["ltc"] }, { name: "A", channels: 1 })).toEqual(["mono"]);
});

test("lists the devices and marks a saved one that is gone", async () => {
  const backend = new EngineBackend();
  const { dialog, user } = await openAudio(backend, RUNNING, { device: "Old DAC" });
  await waitFor(() => expect(deviceSelect(dialog).options).toHaveLength(4));
  expect(optionTexts(deviceSelect(dialog))).toEqual([
    "System default",
    "Speakers (2 ch)",
    "Scarlett 4i4 (4 ch)",
    "Old DAC (not connected)",
  ]);
  expect(deviceSelect(dialog).value).toBe("Old DAC");
  expect(backend.asked).toBe(1);

  backend.deviceList = [...backend.deviceList, { name: "Old DAC", channels: 2, isDefault: false }];
  await user.click(dialog.getByRole("button", { name: "Refresh" }));
  await waitFor(() => expect(optionTexts(deviceSelect(dialog))).toContain("Old DAC (2 ch)"));
  expect(optionTexts(deviceSelect(dialog))).not.toContain("Old DAC (not connected)");
  expect(backend.asked).toBe(2);

  // A list that cannot be read is an empty one.
  backend.failDevices = true;
  await user.click(dialog.getByRole("button", { name: "Refresh" }));
  await waitFor(() =>
    expect(optionTexts(deviceSelect(dialog))).toEqual([
      "System default",
      "Old DAC (not connected)",
    ]),
  );
});

test("saves the chosen device", async () => {
  const backend = new EngineBackend();
  const { dialog, user } = await openAudio(backend);
  await waitFor(() => expect(deviceSelect(dialog).options).toHaveLength(3));
  expect(deviceSelect(dialog).value).toBe("");
  await user.selectOptions(deviceSelect(dialog), "Scarlett 4i4");
  expect(saved().device).toBe("Scarlett 4i4");
  expect((await backend.loadSettings()).audioOutput.device).toBe("Scarlett 4i4");
  await user.selectOptions(deviceSelect(dialog), "");
  expect(saved().device).toBeNull();
});

test("shows one routing row per channel of the open device, with the default routing", async () => {
  const { dialog } = await openAudio();
  const rows = [1, 2, 3, 4].map(
    (n) => dialog.getByRole("combobox", { name: `Channel ${n}` }) as HTMLSelectElement,
  );
  expect(rows.map((row) => row.value)).toEqual(["left", "right", "mute", "mute"]);
  expect(dialog.queryByRole("combobox", { name: "Channel 5" })).toBeNull();
  expect(optionTexts(rows[0] as HTMLSelectElement)).toEqual([
    "Mute",
    "Track Audio Left",
    "Track Audio Right",
    "Track Audio Mono",
    "LTC",
  ]);
  expect(dialog.getByText("In use: Scarlett 4i4, 4 channels, 48000 Hz")).toBeTruthy();
});

test("saves a routing change under the device name", async () => {
  const { dialog, user } = await openAudio(new EngineBackend(), RUNNING, {
    routes: { Other: ["ltc"] },
  });
  await user.selectOptions(dialog.getByRole("combobox", { name: "Channel 3" }), "ltc");
  expect(saved().routes).toEqual({
    Other: ["ltc"],
    "Scarlett 4i4": ["left", "right", "ltc", "mute"],
  });
  await user.selectOptions(dialog.getByRole("combobox", { name: "Channel 1" }), "mono");
  expect(saved().routes["Scarlett 4i4"]).toEqual(["mono", "right", "ltc", "mute"]);
});

test("shows mute for channels the saved routing does not cover", async () => {
  const { dialog, user } = await openAudio(new EngineBackend(), RUNNING, {
    routes: { "Scarlett 4i4": ["ltc"] },
  });
  const value = (n: number) =>
    (dialog.getByRole("combobox", { name: `Channel ${n}` }) as HTMLSelectElement).value;
  // Channel 2 is not Track Audio Right here: the engine plays Mute on it.
  expect([1, 2, 3, 4].map(value)).toEqual(["ltc", "mute", "mute", "mute"]);
  // A change writes the whole list, the padded channels as Mute.
  await user.selectOptions(dialog.getByRole("combobox", { name: "Channel 4" }), "left");
  expect(saved().routes["Scarlett 4i4"]).toEqual(["ltc", "mute", "mute", "left"]);
});

test("offers only the first 64 channels of a larger device", async () => {
  const big: EngineStatus = {
    ...RUNNING,
    device: { name: "MADI", channels: 128, sampleRate: 48000 },
  };
  const { dialog, user } = await openAudio(new EngineBackend(), big);
  expect(dialog.getByRole("combobox", { name: "Channel 64" })).toBeTruthy();
  expect(dialog.queryByRole("combobox", { name: "Channel 65" })).toBeNull();
  expect(dialog.getByText("Channels after 64 cannot be used.")).toBeTruthy();
  await user.selectOptions(dialog.getByRole("combobox", { name: "Channel 64" }), "ltc");
  const routes = saved().routes.MADI ?? [];
  expect(routes).toHaveLength(64);
  expect(routes[63]).toBe("ltc");
  expect(routes.slice(0, 3)).toEqual(["left", "right", "mute"]);
});

test("has no routing table without a device", async () => {
  const lost: EngineStatus = {
    ...RUNNING,
    device: null,
    problem: { code: "deviceLost", message: "the device went away" },
  };
  const { dialog } = await openAudio(new EngineBackend(), lost);
  expect(dialog.queryByRole("combobox", { name: "Channel 1" })).toBeNull();
  const line = dialog.getByText("Audio device disconnected: press Play once it is back");
  expect(line.getAttribute("title")).toBe("the device went away");
  act(() => useEngineStatus.setState({ status: { ...lost, problem: null } }));
  expect(dialog.getByText("No audio device: playing silently")).toBeTruthy();
});

test("a lost device is told as on the transport bar: silent while playing, press Play stopped", async () => {
  const backend = new EngineBackend();
  const doc = sampleProject(["/music/song.wav"]);
  const app = await openApp(
    doc,
    backend,
    createEngineTransport(backend.audio, () => 0),
  );
  const { transport } = app.services;
  await waitFor(() => expect(transport.getState().trackId).toBe(doc.tracks[0]?.id));
  act(() =>
    useEngineStatus.setState({
      status: {
        ...RUNNING,
        device: null,
        problem: { code: "deviceLost", message: "the device went away" },
      },
    }),
  );
  await app.user.keyboard("{Control>},{/Control}");
  const dialog = within(await screen.findByRole("dialog", { name: "Settings" }));
  await app.user.click(dialog.getByRole("tab", { name: "Audio Output" }));
  const stopped = "Audio device disconnected: press Play once it is back";
  expect(dialog.getByText(stopped).getAttribute("title")).toBe("the device went away");
  act(() => transport.play());
  expect(transport.getState().status).not.toBe("stopped");
  expect(
    dialog.getByText("Audio device disconnected: music is silent, timecode runs on"),
  ).toBeTruthy();
  act(() => transport.pause());
  expect(dialog.getByText(stopped)).toBeTruthy();
});

test("a lost device that carried LTC says so in Audio settings as on the bar", async () => {
  const backend = new EngineBackend();
  const doc = sampleProject(["/music/song.wav"]);
  const app = await openApp(
    doc,
    backend,
    createEngineTransport(backend.audio, () => 0),
  );
  const { transport } = app.services;
  await waitFor(() => expect(transport.getState().trackId).toBe(doc.tracks[0]?.id));
  await act(() =>
    updateSection("audioOutput", { device: "Old DAC", routes: { "Old DAC": ["left", "ltc"] } }),
  );
  act(() =>
    useEngineStatus.setState({
      status: {
        ...RUNNING,
        device: null,
        problem: { code: "deviceLost", message: "the device went away" },
      },
    }),
  );
  await app.user.keyboard("{Control>},{/Control}");
  const dialog = within(await screen.findByRole("dialog", { name: "Settings" }));
  await app.user.click(dialog.getByRole("tab", { name: "Audio Output" }));
  expect(
    dialog.getByText(
      "Audio device disconnected, and the LTC on it stopped: press Play once it is back",
    ),
  ).toBeTruthy();
  act(() => transport.play());
  expect(
    dialog.getByText(
      "Audio device disconnected: music and the LTC on it are silent, the playhead and other timecode run on",
    ),
  ).toBeTruthy();
});

test("LTC on slot 1's device is read under the name it was chosen by, as wide as it was", () => {
  const output = {
    ...DEFAULT_SETTINGS.audioOutput,
    routes: { "USB Audio (id1)": ["left", "right", "mute", "ltc"] as ChannelSource[] },
  };
  const open = { name: "USB Audio", channels: 4, sampleRate: 48000 };
  const waiting = (lastChannels: number | null): EngineStatus => ({
    ...RUNNING,
    device: null,
    musicSlot: { state: "notConnected", wanted: "USB Audio (id1)", lastChannels },
  });
  // Back under another label, its routing is still the one saved for the name chosen.
  const back = { ...waiting(4), device: open };
  expect(goneWithLtc(back, output)).toBe(true);
  expect(goneWithLtc({ ...back, musicSlot: undefined }, output)).toBe(false);
  expect(goneWithLtc(waiting(2), output)).toBe(false);
  // Never opened: every channel saved may play.
  expect(goneWithLtc(waiting(null), output)).toBe(true);
});

test("slot 1 says what Cuebo waits for while its device is away, and the saved name stays", async () => {
  const away = (musicSlot: NonNullable<EngineStatus["musicSlot"]>): EngineStatus => ({
    ...RUNNING,
    device: null,
    problem: { code: "deviceLost", message: "the device went away" },
    musicSlot,
  });
  const backend = new EngineBackend();
  const { dialog } = await openAudio(
    backend,
    away({ state: "notConnected", wanted: "Old DAC", lastChannels: 2 }),
    { device: "Old DAC" },
  );
  await waitFor(() => expect(deviceSelect(dialog).options).toHaveLength(4));
  expect(deviceSelect(dialog).value).toBe("Old DAC");
  expect(optionTexts(deviceSelect(dialog))).toContain("Old DAC (not connected)");
  const line = dialog.getByText("Not connected · waiting for Old DAC");
  expect(line.getAttribute("title")).toBe("the device went away");
  expect(dialog.queryByText("Audio device disconnected: press Play once it is back")).toBeNull();

  const show = (status: EngineStatus) => act(() => useEngineStatus.setState({ status }));
  show(away({ state: "notConnected", wanted: null, lastChannels: 2 }));
  expect(dialog.getByText("No audio device · Cuebo opens one when it is plugged in")).toBeTruthy();
  show(away({ state: "failed", wanted: "Old DAC", lastChannels: 2 }));
  expect(
    dialog.getByText("Could not open the device · Cuebo tries again every second"),
  ).toBeTruthy();
  show(away({ state: "noDevice", wanted: null, lastChannels: null }));
  expect(dialog.getByText("No audio device · Cuebo opens one when it is plugged in")).toBeTruthy();
  show(away({ state: "connecting", wanted: "Old DAC", lastChannels: 2 }));
  expect(dialog.getByText("Connecting · Old DAC")).toBeTruthy();
  show(away({ state: "connecting", wanted: null, lastChannels: 2 }));
  expect(dialog.getByText("Connecting · System default")).toBeTruthy();
  // Back: the line names the open device, and the list is read again, so it agrees.
  const asked = backend.asked;
  backend.deviceList = [...backend.deviceList, { name: "Old DAC", channels: 2, isDefault: false }];
  const back = { ...RUNNING, device: { name: "Old DAC", channels: 2, sampleRate: 48000 } };
  show({ ...back, musicSlot: { state: "running", wanted: "Old DAC", lastChannels: 2 } });
  expect(dialog.getByText("In use: Old DAC, 2 channels, 48000 Hz")).toBeTruthy();
  await waitFor(() => expect(optionTexts(deviceSelect(dialog))).toContain("Old DAC (2 ch)"));
  expect(optionTexts(deviceSelect(dialog))).not.toContain("Old DAC (not connected)");
  expect(backend.asked).toBe(asked + 1);
  expect(saved().device).toBe("Old DAC");
});

// The file is at 0 dB already, so the shell sees no change and sends nothing.
test("Restore Defaults puts the engine back at 0 dB after a level OSC set", async () => {
  const backend = new EngineBackend();
  backend.shell = true;
  const { dialog, user } = await openAudio(backend, RUNNING, { device: "Scarlett 4i4" });
  act(() => setVolumeFromOsc(128, backend));
  await user.click(dialog.getByRole("button", { name: "Restore Defaults" }));
  await waitFor(async () => expect((await backend.loadSettings()).audioOutput.device).toBeNull());
  expect(backend.levels.at(-1)?.volumeDb).toBe(0);
});

// The twin came back alone, so the system no longer numbers it; the shell routes it as chosen.
test("a device back under another label shows and saves the routing of the name chosen", async () => {
  const { dialog, user } = await openAudio(
    new EngineBackend(),
    {
      ...RUNNING,
      device: { name: "USB Audio", channels: 4, sampleRate: 48000 },
      musicSlot: { state: "running", wanted: "USB Audio (id1)", lastChannels: 4 },
    },
    {
      device: "USB Audio (id1)",
      routes: { "USB Audio (id1)": ["ltc", "mono", "mute", "right"] },
    },
  );
  const row = (n: number) =>
    dialog.getByRole("combobox", { name: `Channel ${n}` }) as HTMLSelectElement;
  expect([1, 2, 3, 4].map((n) => row(n).value)).toEqual(["ltc", "mono", "mute", "right"]);
  await user.selectOptions(row(3), "left");
  expect(saved().routes).toEqual({ "USB Audio (id1)": ["ltc", "mono", "left", "right"] });
  await user.click(dialog.getByRole("button", { name: "Restore Defaults" }));
  expect(saved().routes).toEqual({});
});

test("a device open under another label is shown as connected under the name chosen", async () => {
  const backend = new EngineBackend();
  backend.deviceList = [
    ...backend.deviceList,
    { name: "USB Audio", channels: 4, isDefault: false },
  ];
  const { dialog } = await openAudio(
    backend,
    {
      ...RUNNING,
      device: { name: "USB Audio", channels: 4, sampleRate: 48000 },
      musicSlot: { state: "running", wanted: "USB Audio (id1)", lastChannels: 4 },
    },
    { device: "USB Audio (id1)" },
  );
  await waitFor(() => expect(optionTexts(deviceSelect(dialog))).toContain("USB Audio (4 ch)"));
  const options = optionTexts(deviceSelect(dialog));
  expect(options).toContain("USB Audio (id1) (4 ch)");
  expect(options).not.toContain("USB Audio (id1) (not connected)");
  expect(deviceSelect(dialog).value).toBe("USB Audio (id1)");
});

test("a device that went stays not connected while another one is open", async () => {
  const { dialog } = await openAudio(
    new EngineBackend(),
    // The status has not caught up yet with the device just saved.
    { ...RUNNING, musicSlot: { state: "running", wanted: "Scarlett 4i4", lastChannels: 4 } },
    { device: "Old DAC" },
  );
  await waitFor(() =>
    expect(optionTexts(deviceSelect(dialog))).toContain("Old DAC (not connected)"),
  );
});

test("routing for a device can be read under another name", () => {
  const device = { name: "USB Audio", channels: 2 };
  expect(routingFor({ "USB Audio (id1)": ["ltc"] }, device, "USB Audio (id1)")).toEqual([
    "ltc",
    "mute",
  ]);
  expect(routingFor({ "USB Audio": ["ltc"] }, device)).toEqual(["ltc", "mute"]);
});

test("restores the defaults", async () => {
  const backend = new EngineBackend();
  const { dialog, user } = await openAudio(backend, RUNNING, {
    device: "Scarlett 4i4",
    volumeDb: -12,
    routes: { "Scarlett 4i4": ["ltc", "ltc", "ltc", "ltc"], Other: ["mono"] },
  });
  await user.click(dialog.getByRole("button", { name: "Restore Defaults" }));
  expect(saved()).toEqual({
    device: null,
    volumeDb: 0,
    routes: { Other: ["mono"] },
    ltcSlots: DEFAULT_SETTINGS.audioOutput.ltcSlots,
    cacheCapGb: 20,
  });
  expect((await backend.loadSettings()).audioOutput.volumeDb).toBe(0);
  expect(deviceSelect(dialog).value).toBe("");
  expect((dialog.getByRole("combobox", { name: "Channel 1" }) as HTMLSelectElement).value).toBe(
    "left",
  );
});

test("without an engine the section says so and its controls are off", async () => {
  const { dialog } = await openAudio(new MemoryBackend(), null);
  expect(dialog.getByText("No audio engine in this build")).toBeTruthy();
  expect(deviceSelect(dialog).disabled).toBe(true);
  expect((dialog.getByRole("button", { name: "Refresh" }) as HTMLButtonElement).disabled).toBe(
    true,
  );
  expect(
    (dialog.getByRole("button", { name: "Restore Defaults" }) as HTMLButtonElement).disabled,
  ).toBe(true);
});

const TWINS: AudioDevice[] = [
  { name: "Speakers", channels: 2, isDefault: true },
  { id: "alsa:id2", name: "USB (id2)", channels: 2, isDefault: false },
  { id: "alsa:id1", name: "USB (id1)", channels: 4, isDefault: false },
];
const chosenText = (select: HTMLSelectElement) => select.selectedOptions[0]?.textContent;
const slotSelect = (dialog: ReturnType<typeof within>, n: number) =>
  dialog.getByRole("combobox", { name: `Slot ${n} device` }) as HTMLSelectElement;
const SLOT_OFF = { state: "off" as const, device: null, lastChannels: null };

test("slot 1 finds its device by id, under the label it has now", async () => {
  const backend = new EngineBackend();
  backend.deviceList = TWINS;
  const { dialog } = await openAudio(backend, RUNNING, { device: "USB", deviceId: "alsa:id1" });
  await waitFor(() => expect(deviceSelect(dialog).options).toHaveLength(4));
  expect(chosenText(deviceSelect(dialog))).toBe("USB (id1) (4 ch)");
});

const BY_LABEL: AudioDevice[] = [{ id: "alsa:id1", name: "USB", channels: 2, isDefault: false }];

test("a device saved by name is offered apart from its listed entry, which saves its id", async () => {
  const backend = new EngineBackend();
  backend.deviceList = BY_LABEL;
  const { dialog, user } = await openAudio(backend, RUNNING, { device: "USB" });
  await waitFor(() => expect(deviceSelect(dialog).options).toHaveLength(3));
  expect(deviceSelect(dialog).value).toBe("USB");
  expect(optionTexts(deviceSelect(dialog))).toEqual([
    "System default",
    "USB (2 ch)",
    "USB (by name)",
  ]);
  await user.selectOptions(deviceSelect(dialog), "USB (2 ch)");
  expect(saved().device).toBe("USB");
  expect(saved().deviceId).toBe("alsa:id1");
  expect(chosenText(deviceSelect(dialog))).toBe("USB (2 ch)");
});

test("picking the entry of a device saved by name saves nothing", async () => {
  const backend = new EngineBackend();
  backend.deviceList = BY_LABEL;
  const { dialog, user } = await openAudio(backend, RUNNING, { device: "USB" });
  await waitFor(() => expect(deviceSelect(dialog).options).toHaveLength(3));
  const before = saved();
  await user.selectOptions(deviceSelect(dialog), "USB (by name)");
  expect(saved()).toBe(before);
});

test("an LTC slot saved by name is offered apart from its listed entry, which saves its id", async () => {
  const backend = new EngineBackend();
  backend.deviceList = BY_LABEL;
  const slot = { ...DEFAULT_LTC_SLOT, enabled: true, device: "USB" };
  const { dialog, user } = await openAudio(
    backend,
    { ...RUNNING, ltcSlots: [SLOT_OFF, SLOT_OFF] },
    { ltcSlots: [slot, OFF_SLOT] },
  );
  await waitFor(() => expect(slotSelect(dialog, 2).options).toHaveLength(3));
  expect(slotSelect(dialog, 2).value).toBe("USB");
  expect(chosenText(slotSelect(dialog, 2))).toBe("USB (by name)");
  const before = saved();
  await user.selectOptions(slotSelect(dialog, 2), "USB (by name)");
  expect(saved()).toBe(before);
  await user.selectOptions(slotSelect(dialog, 2), "USB (2 ch)");
  expect(saved().ltcSlots[0]?.deviceId).toBe("alsa:id1");
});

test("choosing a device saves its label and its id", async () => {
  const backend = new EngineBackend();
  backend.deviceList = TWINS;
  const { dialog, user } = await openAudio(backend);
  await waitFor(() => expect(deviceSelect(dialog).options).toHaveLength(4));
  await user.selectOptions(deviceSelect(dialog), "USB (id2) (2 ch)");
  expect(saved().device).toBe("USB (id2)");
  expect(saved().deviceId).toBe("alsa:id2");
  await user.selectOptions(deviceSelect(dialog), "System default");
  expect(saved().device).toBe(null);
  expect(saved().deviceId).toBeUndefined();
});

test("a device saved by id that is gone is not taken for its twin under the same label", async () => {
  const backend = new EngineBackend();
  backend.deviceList = [{ id: "alsa:id2", name: "USB", channels: 2, isDefault: false }];
  const { dialog } = await openAudio(backend, RUNNING, { device: "USB", deviceId: "alsa:id1" });
  await waitFor(() => expect(deviceSelect(dialog).options).toHaveLength(3));
  expect(optionTexts(deviceSelect(dialog))).toEqual([
    "System default",
    "USB (2 ch)",
    "USB (not connected)",
  ]);
  expect(chosenText(deviceSelect(dialog))).toBe("USB (not connected)");
});

test("Restore Defaults leaves no id of the device it leaves", async () => {
  const backend = new EngineBackend();
  backend.deviceList = TWINS;
  const { dialog, user } = await openAudio(backend, RUNNING, {
    device: "USB (id1)",
    deviceId: "alsa:id1",
  });
  await waitFor(() => expect(chosenText(deviceSelect(dialog))).toBe("USB (id1) (4 ch)"));
  await user.click(dialog.getByRole("button", { name: "Restore Defaults" }));
  expect(saved().deviceId).toBeUndefined();
  expect(chosenText(deviceSelect(dialog))).toBe("System default");
});

test("a device saved by id is the one listed under its label without an id, as the engine opens it", async () => {
  const backend = new EngineBackend();
  backend.deviceList = [{ name: "USB", channels: 2, isDefault: false }];
  const { dialog } = await openAudio(backend, RUNNING, { device: "USB", deviceId: "alsa:id1" });
  await waitFor(() => expect(deviceSelect(dialog).options).toHaveLength(2));
  expect(chosenText(deviceSelect(dialog))).toBe("USB (2 ch)");
});

test("slot 1 on a stand-in says so, and its device is not connected", async () => {
  const backend = new EngineBackend();
  backend.deviceList = [{ id: "alsa:id4", name: "USB (id4)", channels: 2, isDefault: false }];
  const { dialog } = await openAudio(
    backend,
    {
      ...RUNNING,
      device: { id: "alsa:id4", name: "USB (id4)", channels: 2, sampleRate: 48000 },
      musicSlot: { state: "running", wanted: "USB (id1)", lastChannels: 2, standIn: true },
    },
    { device: "USB (id1)", deviceId: "alsa:id1" },
  );
  await waitFor(() => expect(deviceSelect(dialog).options).toHaveLength(3));
  expect(chosenText(deviceSelect(dialog))).toBe("USB (id1) (not connected)");
  expect(
    dialog.getByText(
      "In use in place of USB (id1): USB (id4), 2 channels, 48000 Hz · choose it above to keep it",
    ),
  ).toBeTruthy();
});

test("an LTC slot finds and saves its device by id, and its twin is not taken by the other", async () => {
  const backend = new EngineBackend();
  backend.deviceList = TWINS;
  const slot = { ...DEFAULT_LTC_SLOT, enabled: true };
  const { dialog, user } = await openAudio(backend, RUNNING, {
    ltcSlots: [
      { ...slot, device: "USB", deviceId: "alsa:id2" },
      { ...slot, device: "USB", deviceId: "alsa:id1" },
    ],
  });
  await waitFor(() => expect(slotSelect(dialog, 2).options).toHaveLength(4));
  expect(chosenText(slotSelect(dialog, 2))).toBe("USB (id2) (2 ch)");
  const taken = [...slotSelect(dialog, 2).options].filter((option) => option.disabled);
  expect(taken.map((option) => option.textContent)).toEqual(["USB (id1) (used by slot 3)"]);
  await user.selectOptions(slotSelect(dialog, 3), "Speakers (2 ch)");
  await user.selectOptions(slotSelect(dialog, 2), "USB (id1) (4 ch)");
  expect(saved().ltcSlots[0]).toMatchObject({ device: "USB (id1)", deviceId: "alsa:id1" });
  expect(saved().ltcSlots[1]?.deviceId).toBeUndefined();
});

test("an LTC slot on a stand-in says so, and its device is not connected", async () => {
  const backend = new EngineBackend();
  backend.deviceList = [{ id: "alsa:id3", name: "USB (id3)", channels: 2, isDefault: false }];
  const slot = { ...DEFAULT_LTC_SLOT, enabled: true };
  const { dialog } = await openAudio(
    backend,
    {
      ...RUNNING,
      ltcSlots: [
        {
          state: "running",
          device: { id: "alsa:id3", name: "USB (id3)", channels: 2, sampleRate: 48000 },
          lastChannels: 2,
          standIn: true,
        },
        SLOT_OFF,
      ],
    },
    { ltcSlots: [{ ...slot, device: "USB (id1)", deviceId: "alsa:id1" }, OFF_SLOT] },
  );
  await waitFor(() => expect(slotSelect(dialog, 2).options).toHaveLength(3));
  expect(chosenText(slotSelect(dialog, 2))).toBe("USB (id1) (not connected)");
  expect(dialog.getByTestId("slot-2-status").textContent).toBe(
    "Connected in place of USB (id1): USB (id3) · 2 output channels",
  );
});

test("a slot on slot 1's device names the stand-in slot 1 plays on", async () => {
  const backend = new EngineBackend();
  backend.deviceList = [{ id: "alsa:id4", name: "USB (id4)", channels: 2, isDefault: false }];
  const slot = { ...DEFAULT_LTC_SLOT, enabled: true };
  const { dialog } = await openAudio(
    backend,
    {
      ...RUNNING,
      device: { id: "alsa:id4", name: "USB (id4)", channels: 2, sampleRate: 48000 },
      musicSlot: { state: "running", wanted: "USB (id1)", lastChannels: 2, standIn: true },
      ltcSlots: [{ state: "sameAsMusic", device: null, lastChannels: null }, SLOT_OFF],
    },
    {
      device: "USB (id1)",
      deviceId: "alsa:id1",
      ltcSlots: [{ ...slot, device: "USB (id1)", deviceId: "alsa:id1" }, OFF_SLOT],
    },
  );
  expect(dialog.getByTestId("slot-2-status").textContent).toBe(
    "Same device as slot 1, on USB (id4) in place of the one chosen: set LTC on its channels",
  );
  await waitFor(() => expect(slotSelect(dialog, 2).options).toHaveLength(3));
  expect(chosenText(slotSelect(dialog, 2))).toBe("USB (id1) (not connected)");
});

test("a slot on the very device slot 1 plays on in place of its own is on its own device", async () => {
  const backend = new EngineBackend();
  backend.deviceList = [{ id: "alsa:id4", name: "USB (id4)", channels: 2, isDefault: false }];
  const slot = { ...DEFAULT_LTC_SLOT, enabled: true };
  const { dialog } = await openAudio(
    backend,
    {
      ...RUNNING,
      device: { id: "alsa:id4", name: "USB (id4)", channels: 2, sampleRate: 48000 },
      musicSlot: { state: "running", wanted: "USB (id1)", lastChannels: 2, standIn: true },
      ltcSlots: [{ state: "sameAsMusic", device: null, lastChannels: null }, SLOT_OFF],
    },
    {
      device: "USB (id1)",
      deviceId: "alsa:id1",
      ltcSlots: [{ ...slot, device: "USB (id4)", deviceId: "alsa:id4" }, OFF_SLOT],
    },
  );
  expect(dialog.getByTestId("slot-2-status").textContent).toBe(
    "Same device as slot 1: set LTC on its channels",
  );
});

const OFF_SLOT = DEFAULT_LTC_SLOT;
