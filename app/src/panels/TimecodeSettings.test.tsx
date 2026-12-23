import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { expect, test } from "vitest";
import { MemoryBackend } from "../backend/memory";
import {
  type AudioPort,
  DEFAULT_SETTINGS,
  type EngineLevels,
  type EngineStatus,
  type NetworkInterface,
  type Settings,
} from "../backend/port";
import { useSettings } from "../settings/store";
import { startApp } from "../test/app";
import { shellLevels } from "../test/shell";
import { useEngineStatus } from "../transport/engineStatus";
import { setVolumeFromOsc, volumeFromOsc } from "../transport/volume";
import { isIpv4 } from "./TimecodeSettings";

const RUNNING: EngineStatus = {
  device: { name: "Speakers", channels: 2, sampleRate: 48000 },
  problem: null,
  mtc: { state: "off", message: null },
  artnet: { state: "off", message: null },
  virtualMidi: true,
  timecodeIn: { state: "off", rate: null, timecode: null, problem: null, otherTrackId: null },
};

class EngineBackend extends MemoryBackend {
  ports = ["IAC Bus 1", "USB MIDI"];
  interfaces: NetworkInterface[] = [
    { name: "eth0", address: "10.0.0.5", broadcast: "10.0.0.255" },
    { name: "wlan0", address: "192.168.1.20", broadcast: "192.168.1.255" },
  ];
  askedPorts = 0;
  levels: EngineLevels[] = [];
  /** Sends the file's levels on a save, as the shell does. */
  shell = false;
  saves = 0;
  override readonly audio: AudioPort = {
    devices: async () => [],
    midiPorts: async () => {
      this.askedPorts += 1;
      return this.ports;
    },
    networkInterfaces: async () => this.interfaces,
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
    this.saves += 1;
    const heard = this.shell ? shellLevels(await this.loadSettings(), settings) : null;
    await super.saveSettings(settings);
    if (heard) this.levels.push(heard);
  }
}

type Timecode = Settings["timecode"];

async function openTimecode(
  backend: MemoryBackend = new EngineBackend(),
  status: EngineStatus | null = RUNNING,
  timecode: Partial<Timecode> = {},
) {
  await backend.saveSettings({
    ...structuredClone(DEFAULT_SETTINGS),
    audioOutput: { ...DEFAULT_SETTINGS.audioOutput, volumeDb: -6 },
    timecode: { ...structuredClone(DEFAULT_SETTINGS.timecode), ...timecode },
  });
  const app = await startApp(backend);
  act(() => useEngineStatus.setState({ status }));
  await app.user.keyboard("{Control>},{/Control}");
  const dialog = within(await screen.findByRole("dialog", { name: "Settings" }));
  await app.user.click(dialog.getByRole("tab", { name: "Timecode" }));
  if (backend instanceof EngineBackend) backend.saves = 0;
  const group = (name: string) => within(dialog.getByRole("group", { name }));
  return { ...app, dialog, group, mtc: group("MTC"), artnet: group("Art-Net"), ltc: group("LTC") };
}

const saved = () => useSettings.getState().settings.timecode;
const select = (scope: ReturnType<typeof within>, name: string) =>
  scope.getByRole("combobox", { name }) as HTMLSelectElement;
const optionTexts = (element: HTMLSelectElement) =>
  [...element.options].map((option) => option.textContent);

test("an IPv4 address is four numbers from 0 to 255", () => {
  for (const good of ["192.168.1.50", "0.0.0.0", "255.255.255.255", "10.0.0.1"]) {
    expect(isIpv4(good)).toBe(true);
  }
  for (const bad of [
    "300.1.1.1",
    "1.2.3",
    "1.2.3.4.5",
    "abc",
    "",
    " 1.2.3.4",
    "1.2.3.4 ",
    "01.2.3.4",
    "1..2.3",
    "1.2.3.-4",
    "1.2.3.4a",
  ]) {
    expect(isIpv4(bad)).toBe(false);
  }
});

test("offers the virtual port first where the system has one", async () => {
  const { mtc } = await openTimecode();
  const port = select(mtc, "MIDI port");
  await waitFor(() => expect(port.options).toHaveLength(3));
  expect(optionTexts(port)).toEqual(["Cuebo (virtual port)", "IAC Bus 1", "USB MIDI"]);
  expect(port.value).toBe("");
  expect(mtc.queryByText(/loopMIDI/)).toBeNull();
});

test("on Windows the loopMIDI hint shows only while no MIDI port is listed", async () => {
  const backend = new EngineBackend();
  backend.ports = [];
  const { mtc, user } = await openTimecode(backend, { ...RUNNING, virtualMidi: false });
  const hint = "Windows has no virtual MIDI ports. Install loopMIDI and choose its port here.";
  await waitFor(() => expect(backend.askedPorts).toBe(1));
  expect(mtc.getByText(hint)).toBeTruthy();
  backend.ports = ["loopMIDI Port cuebo-mtc"];
  await user.click(mtc.getByRole("button", { name: "Refresh" }));
  await waitFor(() => expect(optionTexts(select(mtc, "MIDI port"))).toHaveLength(2));
  expect(mtc.queryByText(hint)).toBeNull();
});

test("on Windows the built-in GS synth alone still shows the loopMIDI hint", async () => {
  const backend = new EngineBackend();
  backend.ports = ["Microsoft GS Wavetable Synth"];
  const { mtc } = await openTimecode(backend, { ...RUNNING, virtualMidi: false });
  await waitFor(() => expect(optionTexts(select(mtc, "MIDI port"))).toHaveLength(2));
  expect(mtc.getByText(/Install loopMIDI/)).toBeTruthy();
});

test("shows no virtual port on Windows", async () => {
  const { mtc, user } = await openTimecode(new EngineBackend(), { ...RUNNING, virtualMidi: false });
  const port = select(mtc, "MIDI port");
  await waitFor(() => expect(port.options).toHaveLength(3));
  expect(optionTexts(port)).toEqual(["Choose a port", "IAC Bus 1", "USB MIDI"]);
  expect(mtc.queryByText(/loopMIDI/)).toBeNull();
  await user.selectOptions(port, "USB MIDI");
  expect(saved().mtc.port).toBe("USB MIDI");
  // Once a real port is chosen, the empty choice is gone.
  expect(optionTexts(port)).toEqual(["IAC Bus 1", "USB MIDI"]);
});

test("saves the MTC port, offset and switch", async () => {
  const backend = new EngineBackend();
  const { mtc, user } = await openTimecode(backend);
  const port = select(mtc, "MIDI port");
  await waitFor(() => expect(port.options).toHaveLength(3));
  await user.click(mtc.getByRole("checkbox", { name: "Send MIDI Timecode" }));
  expect(saved().mtc).toEqual({ enabled: true, port: null, offsetFrames: 0 });
  await user.selectOptions(port, "IAC Bus 1");
  expect(saved().mtc).toEqual({ enabled: true, port: "IAC Bus 1", offsetFrames: 0 });
  const offset = mtc.getByRole("textbox", { name: "Offset (frames)" });
  await user.clear(offset);
  await user.type(offset, "-4");
  fireEvent.blur(offset);
  expect(saved().mtc).toEqual({ enabled: true, port: "IAC Bus 1", offsetFrames: -4 });
  await user.selectOptions(port, "");
  expect(saved().mtc.port).toBeNull();
  // The other groups were left as they were.
  expect(saved().ltc).toEqual(DEFAULT_SETTINGS.timecode.ltc);
  expect(saved().artnet).toEqual(DEFAULT_SETTINGS.timecode.artnet);
  expect((await backend.loadSettings()).timecode.mtc.offsetFrames).toBe(-4);
});

test("a saved port that is gone is still shown", async () => {
  const backend = new EngineBackend();
  const { mtc, artnet, user } = await openTimecode(backend, RUNNING, {
    mtc: { enabled: true, port: "Old Interface", offsetFrames: 0 },
    artnet: { ...DEFAULT_SETTINGS.timecode.artnet, interface: "eth9" },
  });
  const port = select(mtc, "MIDI port");
  await waitFor(() => expect(port.options).toHaveLength(4));
  expect(optionTexts(port)).toContain("Old Interface (not connected)");
  expect(port.value).toBe("Old Interface");
  const network = select(artnet, "Network interface");
  await waitFor(() => expect(network.options).toHaveLength(4));
  expect(optionTexts(network)).toEqual([
    "Automatic",
    "eth0 (10.0.0.5)",
    "wlan0 (192.168.1.20)",
    "eth9 (not connected)",
  ]);
  expect(network.value).toBe("eth9");
  // Refresh asks for the ports again.
  backend.ports = [...backend.ports, "Old Interface"];
  await user.click(mtc.getByRole("button", { name: "Refresh" }));
  await waitFor(() => expect(optionTexts(port)).toContain("Old Interface"));
  expect(optionTexts(port)).not.toContain("Old Interface (not connected)");
  expect(backend.askedPorts).toBe(2);
});

test("does not save an address that is not IPv4", async () => {
  const backend = new EngineBackend();
  const { artnet, user } = await openTimecode(backend, RUNNING, {
    artnet: { ...DEFAULT_SETTINGS.timecode.artnet, mode: "unicast", address: "10.0.0.20" },
  });
  const address = artnet.getByRole("textbox", { name: "IP address" }) as HTMLInputElement;
  expect(address.value).toBe("10.0.0.20");
  for (const text of ["300.1.1.1", "abc"]) {
    await user.clear(address);
    await user.type(address, text);
    expect(address.getAttribute("aria-invalid")).toBe("true");
    expect(artnet.getByText("Enter an IPv4 address, for example 192.168.1.50")).toBeTruthy();
  }
  expect(backend.saves).toBe(0);
  expect(saved().artnet.address).toBe("10.0.0.20");
  await user.clear(address);
  await user.type(address, "192.168.1.50");
  expect(address.getAttribute("aria-invalid")).not.toBe("true");
  expect(artnet.queryByText("Enter an IPv4 address, for example 192.168.1.50")).toBeNull();
  fireEvent.blur(address);
  expect(saved().artnet.address).toBe("192.168.1.50");
  expect((await backend.loadSettings()).timecode.artnet.address).toBe("192.168.1.50");
});

test("saves the unicast address on blur, not while typing", async () => {
  const backend = new EngineBackend();
  const { artnet, user } = await openTimecode(backend, RUNNING, {
    artnet: { ...DEFAULT_SETTINGS.timecode.artnet, mode: "unicast", address: "10.0.0.20" },
  });
  const address = artnet.getByRole("textbox", { name: "IP address" }) as HTMLInputElement;
  await user.clear(address);
  // "192.168.1.2" is a valid address on the way to the one meant.
  await user.type(address, "192.168.1.20");
  expect(backend.saves).toBe(0);
  expect(saved().artnet.address).toBe("10.0.0.20");
  fireEvent.blur(address);
  await waitFor(() => expect(backend.saves).toBe(1));
  expect(saved().artnet.address).toBe("192.168.1.20");
  // Enter saves too; the same address again saves nothing.
  await user.clear(address);
  await user.type(address, "10.0.0.7{Enter}");
  await waitFor(() => expect(backend.saves).toBe(2));
  expect(saved().artnet.address).toBe("10.0.0.7");
  fireEvent.blur(address);
  expect(backend.saves).toBe(2);
});

test("does not save an invalid address", async () => {
  const backend = new EngineBackend();
  const { artnet, user } = await openTimecode(backend, RUNNING, {
    artnet: { ...DEFAULT_SETTINGS.timecode.artnet, mode: "unicast", address: "10.0.0.20" },
  });
  const address = artnet.getByRole("textbox", { name: "IP address" }) as HTMLInputElement;
  for (const text of ["192.168.1.", "300.1.1.1", "01.2.3.4"]) {
    await user.clear(address);
    await user.type(address, `${text}{Enter}`);
    fireEvent.blur(address);
    expect(address.getAttribute("aria-invalid")).toBe("true");
  }
  expect(backend.saves).toBe(0);
  expect(saved().artnet.address).toBe("10.0.0.20");
});

test("hides the address field for broadcast", async () => {
  const { artnet, user } = await openTimecode();
  expect((artnet.getByRole("radio", { name: "Broadcast" }) as HTMLInputElement).checked).toBe(true);
  expect(artnet.queryByRole("textbox", { name: "IP address" })).toBeNull();
  await user.click(artnet.getByRole("radio", { name: "One address" }));
  expect(saved().artnet.mode).toBe("unicast");
  expect(artnet.getByRole("textbox", { name: "IP address" })).toBeTruthy();
  await user.click(artnet.getByRole("radio", { name: "Broadcast" }));
  expect(saved().artnet.mode).toBe("broadcast");
  expect(artnet.queryByRole("textbox", { name: "IP address" })).toBeNull();
  await user.click(artnet.getByRole("checkbox", { name: "Send Art-Net timecode" }));
  expect(saved().artnet.enabled).toBe(true);
  await user.selectOptions(select(artnet, "Network interface"), "wlan0");
  expect(saved().artnet.interface).toBe("wlan0");
});

test("shows why an output failed", async () => {
  const { mtc, artnet } = await openTimecode(new EngineBackend(), {
    ...RUNNING,
    mtc: { state: "running", message: null },
    artnet: { state: "failed", message: "no such interface: eth9" },
  });
  expect(mtc.getByText("Sending")).toBeTruthy();
  expect(artnet.getByText("Failed")).toBeTruthy();
  expect(artnet.getByText("no such interface: eth9")).toBeTruthy();
  act(() =>
    useEngineStatus.setState({
      status: { ...RUNNING, mtc: { state: "failed", message: "port in use" } },
    }),
  );
  expect(mtc.getByText("Failed")).toBeTruthy();
  expect(mtc.getByText("port in use")).toBeTruthy();
  expect(artnet.getByText("Off")).toBeTruthy();
});

test("clamps offsets to -30..30", async () => {
  const { mtc, artnet, user } = await openTimecode();
  const mtcOffset = mtc.getByRole("textbox", { name: "Offset (frames)" }) as HTMLInputElement;
  await user.clear(mtcOffset);
  await user.type(mtcOffset, "100");
  fireEvent.blur(mtcOffset);
  expect(saved().mtc.offsetFrames).toBe(30);
  expect(mtcOffset.value).toBe("30");
  const artnetOffset = artnet.getByRole("textbox", { name: "Offset (frames)" }) as HTMLInputElement;
  await user.clear(artnetOffset);
  await user.type(artnetOffset, "-45");
  fireEvent.blur(artnetOffset);
  expect(saved().artnet.offsetFrames).toBe(-30);
  // An empty field or one that is not a whole number keeps what was saved.
  for (const text of ["", "abc", "2.5"]) {
    await user.clear(artnetOffset);
    if (text) await user.type(artnetOffset, text);
    fireEvent.blur(artnetOffset);
    expect(saved().artnet.offsetFrames).toBe(-30);
    expect(artnetOffset.value).toBe("-30");
  }
});

test("moves the LTC level with the engine while dragging and saves it on release", async () => {
  const backend = new EngineBackend();
  const { ltc } = await openTimecode(backend);
  const level = ltc.getByRole("slider", { name: "LTC level" });
  fireEvent.change(level, { target: { value: -24 } });
  fireEvent.change(level, { target: { value: -30 } });
  expect(backend.levels.at(-1)).toEqual({ volumeDb: -6, ltcLevelDb: -30, ltcMuted: false });
  expect(backend.saves).toBe(0);
  expect(ltc.getByText("-30 dB")).toBeTruthy();
  fireEvent.pointerUp(level);
  await waitFor(() => expect(backend.saves).toBe(1));
  expect(saved().ltc).toEqual({ levelDb: -30, muted: false });
  const mute = ltc.getByRole("checkbox", { name: "Mute LTC" });
  fireEvent.click(mute);
  await waitFor(() => expect(backend.saves).toBe(2));
  expect(saved().ltc).toEqual({ levelDb: -30, muted: true });
  expect(backend.levels.at(-1)).toEqual({ volumeDb: -6, ltcLevelDb: -30, ltcMuted: true });
});

// The shell sends the file's levels on every save, so the file must have OSC's level by then.
test("a level OSC set and the file does not have yet stays on when LTC changes", async () => {
  const backend = new EngineBackend();
  backend.shell = true;
  const { ltc } = await openTimecode(backend);
  const osc = volumeFromOsc(128);
  act(() => setVolumeFromOsc(128, backend));
  let from = backend.levels.length;
  fireEvent.click(ltc.getByRole("checkbox", { name: "Mute LTC" }));
  await waitFor(async () => expect((await backend.loadSettings()).timecode.ltc.muted).toBe(true));
  // One write: a first one with the old LTC would sound it again after the engine muted it.
  expect(backend.saves).toBe(1);
  expect(backend.levels.slice(from)).toEqual([
    { volumeDb: osc, ltcLevelDb: -18, ltcMuted: true },
    { volumeDb: osc, ltcLevelDb: -18, ltcMuted: true },
  ]);

  act(() => setVolumeFromOsc(64, backend));
  const level = ltc.getByRole("slider", { name: "LTC level" });
  fireEvent.change(level, { target: { value: -30 } });
  from = backend.levels.length;
  fireEvent.pointerUp(level);
  await waitFor(async () => expect((await backend.loadSettings()).timecode.ltc.levelDb).toBe(-30));
  expect(backend.saves).toBe(2);
  expect(backend.levels.slice(from)).toEqual([
    { volumeDb: volumeFromOsc(64), ltcLevelDb: -30, ltcMuted: true },
  ]);
});

test("Restore Defaults keeps a level OSC set and the file does not have yet", async () => {
  const backend = new EngineBackend();
  backend.shell = true;
  const { dialog, user } = await openTimecode(backend, RUNNING, {
    ltc: { levelDb: -10, muted: true },
  });
  act(() => setVolumeFromOsc(128, backend));
  const from = backend.levels.length;
  await user.click(dialog.getByRole("button", { name: "Restore Defaults" }));
  await waitFor(async () => expect((await backend.loadSettings()).timecode.ltc.muted).toBe(false));
  expect(backend.saves).toBe(1);
  expect(backend.levels.slice(from)).toEqual([
    { volumeDb: volumeFromOsc(128), ltcLevelDb: -18, ltcMuted: false },
  ]);
});

test("restores the defaults", async () => {
  const { dialog, mtc, user } = await openTimecode(new EngineBackend(), RUNNING, {
    ltc: { levelDb: -10, muted: true },
    mtc: { enabled: true, port: "IAC Bus 1", offsetFrames: 5 },
    artnet: {
      enabled: true,
      interface: "eth0",
      mode: "unicast",
      address: "10.0.0.20",
      offsetFrames: -3,
    },
  });
  await user.click(dialog.getByRole("button", { name: "Restore Defaults" }));
  expect(saved()).toEqual(DEFAULT_SETTINGS.timecode);
  expect((mtc.getByRole("textbox", { name: "Offset (frames)" }) as HTMLInputElement).value).toBe(
    "0",
  );
});

test("without an engine the section says so and its controls are off", async () => {
  const { dialog, mtc, artnet, ltc } = await openTimecode(new MemoryBackend(), null);
  expect(dialog.getByText("No audio engine in this build")).toBeTruthy();
  expect((ltc.getByRole("slider", { name: "LTC level" }) as HTMLInputElement).disabled).toBe(true);
  expect((select(mtc, "MIDI port") as HTMLSelectElement).disabled).toBe(true);
  expect(
    (mtc.getByRole("checkbox", { name: "Send MIDI Timecode" }) as HTMLInputElement).disabled,
  ).toBe(true);
  expect((artnet.getByRole("radio", { name: "One address" }) as HTMLInputElement).disabled).toBe(
    true,
  );
  expect(
    (dialog.getByRole("button", { name: "Restore Defaults" }) as HTMLButtonElement).disabled,
  ).toBe(true);
});
