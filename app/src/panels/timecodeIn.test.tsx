import { act, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, expect, test } from "vitest";
import { MemoryAudio, MemoryBackend } from "../backend/memory";
import { DEFAULT_SETTINGS, type Settings } from "../backend/port";
import en from "../i18n/en.json";
import vi from "../i18n/vi.json";
import { updateSection, useSettings } from "../settings/store";
import { resetShowMode, setShowMode } from "../show/showMode";
import { openApp, sampleProject, startApp } from "../test/app";
import { createEngineTransport } from "../transport/engine";

class ChaseBackend extends MemoryBackend {
  override readonly audio: MemoryAudio = new MemoryAudio();
}

beforeEach(() => {
  resetShowMode();
});

const timecodeIn = () => useSettings.getState().settings.timecodeIn;
const group = (name: string) => within(screen.getByRole("group", { name }));
const inGroup = () => group("Timecode in");

function backendWithLists() {
  const backend = new ChaseBackend();
  backend.audio.inputs = [
    { name: "Interface A", channels: 4 },
    { name: "Mic", channels: 1 },
  ];
  backend.audio.ports = ["IAC Bus 1", "USB MIDI"];
  backend.audio.inputPorts = ["IAC Bus 1", "Desk out"];
  backend.audio.interfaces = [
    { name: "eth0", address: "10.0.0.5", broadcast: "10.0.0.255" },
    { name: "wlan0", address: "192.168.1.20", broadcast: "192.168.1.255" },
  ];
  return backend;
}

async function openSettings(
  backend: ChaseBackend = backendWithLists(),
  patch: Partial<Settings> = {},
) {
  await backend.saveSettings({ ...structuredClone(DEFAULT_SETTINGS), ...patch });
  const app = await startApp(backend);
  await app.user.keyboard("{Control>},{/Control}");
  const dialog = within(await screen.findByRole("dialog", { name: "Settings" }));
  await app.user.click(dialog.getByRole("tab", { name: "Timecode" }));
  return { ...app, backend, dialog };
}

const select = (scope: ReturnType<typeof within>, name: string) =>
  scope.getByRole("combobox", { name }) as HTMLSelectElement;

test("the Timecode in half starts Off, with no other field", async () => {
  await openSettings();
  expect(select(inGroup(), "Source").value).toBe("disabled");
  expect([...select(inGroup(), "Source").options].map((option) => option.textContent)).toEqual([
    "Off",
    "LTC audio input",
    "MIDI Timecode",
    "Art-Net timecode",
  ]);
  for (const name of ["Input device", "MIDI port", "Network interface"]) {
    expect(inGroup().queryByRole("combobox", { name })).toBeNull();
  }
  expect(inGroup().queryByRole("radio", { name: "Follow" })).toBeNull();
  expect(inGroup().queryByLabelText("Offset (frames)")).toBeNull();
  // The output half is still there under its own heading.
  expect(screen.getByRole("heading", { name: "Timecode out" })).toBeTruthy();
  expect(group("MTC")).toBeTruthy();
});

test("LTC audio input offers the input devices and the channels of the one chosen", async () => {
  const { user } = await openSettings();
  await user.selectOptions(select(inGroup(), "Source"), "ltc");
  expect(timecodeIn().source).toBe("ltc");
  const device = await waitFor(() => {
    const element = select(inGroup(), "Input device");
    expect([...element.options].length).toBeGreaterThan(1);
    return element;
  });
  expect([...device.options].map((option) => option.textContent)).toEqual([
    "System default",
    "Interface A (4 ch)",
    "Mic (1 ch)",
  ]);
  expect(inGroup().queryByRole("combobox", { name: "MIDI port" })).toBeNull();
  expect(inGroup().queryByRole("combobox", { name: "Network interface" })).toBeNull();
  await user.selectOptions(device, "Interface A");
  expect(timecodeIn().ltc.device).toBe("Interface A");
  const channel = select(inGroup(), "Channel");
  expect([...channel.options].map((option) => option.textContent)).toEqual([
    "Channel 1",
    "Channel 2",
    "Channel 3",
    "Channel 4",
  ]);
  await user.selectOptions(channel, "Channel 3");
  expect(timecodeIn().ltc.channel).toBe(2);
  // A device with fewer channels brings the channel back into range.
  await user.selectOptions(device, "Mic");
  expect(timecodeIn().ltc).toEqual({ device: "Mic", channel: 0 });
});

test("MIDI Timecode offers the virtual port Cuebo In first, then the input ports", async () => {
  const { user } = await openSettings();
  await user.selectOptions(select(inGroup(), "Source"), "mtc");
  const port = await waitFor(() => {
    const element = select(inGroup(), "MIDI port");
    expect([...element.options].length).toBeGreaterThan(1);
    return element;
  });
  expect([...port.options].map((option) => option.textContent)).toEqual([
    "Cuebo In (virtual port)",
    "IAC Bus 1",
    "Desk out",
  ]);
  expect(port.value).toBe("");
  await user.selectOptions(port, "Desk out");
  expect(timecodeIn().mtc.port).toBe("Desk out");
  expect(inGroup().queryByRole("combobox", { name: "Input device" })).toBeNull();
});

test("without a virtual MIDI port the list starts with a prompt, and listed ports hide the loopMIDI hint", async () => {
  const backend = backendWithLists();
  const { user } = await openSettings(backend);
  act(() => backend.audio.setStatus({ virtualMidi: false }));
  await user.selectOptions(select(inGroup(), "Source"), "mtc");
  const port = select(inGroup(), "MIDI port");
  expect(port.options[0]?.textContent).toBe("Choose a port");
  await waitFor(() => expect(port.options).toHaveLength(3));
  expect(inGroup().queryByText(/loopMIDI/)).toBeNull();
});

test("without a virtual MIDI port and with no input port listed, loopMIDI is named", async () => {
  const backend = backendWithLists();
  backend.audio.inputPorts = [];
  const { user } = await openSettings(backend);
  act(() => backend.audio.setStatus({ virtualMidi: false }));
  await user.selectOptions(select(inGroup(), "Source"), "mtc");
  expect(await inGroup().findByText(/loopMIDI/)).toBeTruthy();
});

test("Art-Net takes an interface and a stream, empty meaning every stream", async () => {
  const { user } = await openSettings();
  await user.selectOptions(select(inGroup(), "Source"), "artnet");
  await waitFor(() =>
    expect([...select(inGroup(), "Network interface").options].length).toBeGreaterThan(1),
  );
  await user.selectOptions(select(inGroup(), "Network interface"), "eth0");
  expect(timecodeIn().artnet.interface).toBe("eth0");
  const stream = inGroup().getByLabelText("Stream") as HTMLInputElement;
  expect(stream.value).toBe("");
  await user.type(stream, "5");
  await user.tab();
  expect(timecodeIn().artnet.stream).toBe(5);
  await user.clear(stream);
  await user.type(stream, "300");
  await user.tab();
  expect(timecodeIn().artnet.stream).toBe(5);
  expect(inGroup().getByText(/0 to 255/)).toBeTruthy();
  await user.clear(stream);
  await user.tab();
  expect(timecodeIn().artnet.stream).toBeNull();
  expect(inGroup().queryByText(/0 to 255/)).toBeNull();
  await user.type(stream, "7{Enter}");
  expect(timecodeIn().artnet.stream).toBe(7);
  expect(screen.getByRole("dialog", { name: "Settings" })).toBeTruthy();
});

test("Follow is the mode at first; Chase, the offset and the freewheel are saved", async () => {
  const { user } = await openSettings();
  await user.selectOptions(select(inGroup(), "Source"), "mtc");
  expect((inGroup().getByRole("radio", { name: "Follow" }) as HTMLInputElement).checked).toBe(true);
  await user.click(inGroup().getByRole("radio", { name: "Chase" }));
  expect(timecodeIn().mode).toBe("chase");
  const offset = inGroup().getByLabelText("Offset (frames)") as HTMLInputElement;
  await user.clear(offset);
  await user.type(offset, "99");
  await user.tab();
  expect(timecodeIn().offsetFrames).toBe(30);
  const freewheel = inGroup().getByLabelText("Freewheel (frames)") as HTMLInputElement;
  expect(freewheel.value).toBe("10");
  await user.clear(freewheel);
  await user.type(freewheel, "400");
  await user.tab();
  expect(timecodeIn().freewheelFrames).toBe(250);
  await user.clear(freewheel);
  await user.type(freewheel, "0");
  await user.tab();
  expect(timecodeIn().freewheelFrames).toBe(0);
  await user.clear(freewheel);
  await user.type(freewheel, "abc");
  await user.tab();
  expect(timecodeIn().freewheelFrames).toBe(0);
  expect(freewheel.value).toBe("0");
});

test("the MIDI port of MTC in cannot be the one MTC out sends on", async () => {
  const settings = structuredClone(DEFAULT_SETTINGS);
  settings.timecode.mtc = { enabled: true, port: "IAC Bus 1", offsetFrames: 0 };
  const { user } = await openSettings(backendWithLists(), { timecode: settings.timecode });
  await user.selectOptions(select(inGroup(), "Source"), "mtc");
  const port = await waitFor(() => {
    const element = select(inGroup(), "MIDI port");
    expect([...element.options].length).toBeGreaterThan(1);
    return element;
  });
  await user.selectOptions(port, "IAC Bus 1");
  expect(inGroup().getByRole("alert").textContent).toBe(
    "MIDI Timecode in and out cannot use the same port.",
  );
  expect(timecodeIn().mtc.port).toBeNull();
  expect(port.value).toBe("");
  // Another port clears it.
  await user.selectOptions(port, "Desk out");
  expect(inGroup().queryByRole("alert")).toBeNull();
  expect(timecodeIn().mtc.port).toBe("Desk out");
  // The same goes the other way round: the output cannot move onto the input's port.
  await user.selectOptions(select(group("MTC"), "MIDI port"), "USB MIDI");
  expect(useSettings.getState().settings.timecode.mtc.port).toBe("USB MIDI");
  await user.selectOptions(select(inGroup(), "MIDI port"), "IAC Bus 1");
  expect(timecodeIn().mtc.port).toBe("IAC Bus 1");
  await user.selectOptions(select(group("MTC"), "MIDI port"), "IAC Bus 1");
  expect(group("MTC").getByRole("alert").textContent).toBe(
    "MIDI Timecode in and out cannot use the same port.",
  );
  expect(useSettings.getState().settings.timecode.mtc.port).toBe("USB MIDI");
});

test("Show Mode locks the source and the mode, and the other fields stay", async () => {
  const { user } = await openSettings();
  await user.selectOptions(select(inGroup(), "Source"), "mtc");
  // Turning Show Mode on closes the dialogs; Settings can be opened again in it.
  await act(() => setShowMode(true));
  await user.keyboard("{Control>},{/Control}");
  const dialog = within(await screen.findByRole("dialog", { name: "Settings" }));
  await user.click(dialog.getByRole("tab", { name: "Timecode" }));
  expect(select(inGroup(), "Source").disabled).toBe(true);
  expect((inGroup().getByRole("radio", { name: "Follow" }) as HTMLInputElement).disabled).toBe(
    true,
  );
  expect((inGroup().getByRole("radio", { name: "Chase" }) as HTMLInputElement).disabled).toBe(true);
  expect((inGroup().getByLabelText("Offset (frames)") as HTMLInputElement).disabled).toBe(false);
  expect(timecodeIn().source).toBe("mtc");
});

test("the group tells what the engine hears and what is wrong", async () => {
  const { backend, user } = await openSettings();
  await user.selectOptions(select(inGroup(), "Source"), "ltc");
  const says = (state: Parameters<MemoryAudio["setTimecodeIn"]>[0]) =>
    act(() => backend.audio.setTimecodeIn(state));
  for (const [state, text] of [
    ["noSignal", "No signal"],
    ["locking", "Locking"],
    ["locked", "Locked"],
    ["freewheel", "Freewheeling"],
    ["stopped", "Stopped"],
    ["off", "Off"],
  ] as const) {
    says({ state });
    expect(inGroup().getByTestId("timecode-in-state").textContent).toBe(text);
  }
  says({ state: "noSignal", problem: "inputDevice" });
  // Told by the device picker, under the name of the device.
  expect(inGroup().getByTestId("ltc-in-device").textContent).toBe("System default will not open");
  expect(inGroup().getByRole("status").textContent).not.toContain("Cannot open");
  says({ problem: "portInUse" });
  expect(inGroup().getByRole("status").textContent).toContain("Port 6454 is in use");
});

test("the LTC input picker tells the device in use, even one back under another label", async () => {
  const { backend, user } = await openSettings();
  await user.selectOptions(select(inGroup(), "Source"), "ltc");
  const says = (state: Parameters<MemoryAudio["setTimecodeIn"]>[0]) =>
    act(() => backend.audio.setTimecodeIn(state));
  const line = () => inGroup().getByTestId("ltc-in-device").textContent;
  says({ state: "noSignal", device: "Interface A" });
  expect(line()).toBe("In use: Interface A");
  await user.selectOptions(select(inGroup(), "Input device"), "Mic");
  says({ device: null, problem: "inputDevice" });
  expect(line()).toBe("Mic will not open");
  // Chosen as the second of two, back as the only one.
  await act(() => updateSection("timecodeIn", { ltc: { device: "Mic #2", channel: 0 } }));
  says({ device: "Mic", problem: null });
  expect(line()).toBe("In use: Mic");
  const device = select(inGroup(), "Input device");
  expect(device.value).toBe("Mic #2");
  expect(device.selectedOptions[0]?.textContent).toBe("Mic #2 (1 ch)");
  says({ device: null, problem: "inputDevice" });
  expect(select(inGroup(), "Input device").selectedOptions[0]?.textContent).toBe(
    "Mic #2 (not connected)",
  );
});

test("Restore Defaults puts the Timecode in half back too", async () => {
  const { user, dialog } = await openSettings();
  await user.selectOptions(select(inGroup(), "Source"), "mtc");
  await user.click(inGroup().getByRole("radio", { name: "Chase" }));
  await user.click(dialog.getByRole("button", { name: "Restore Defaults" }));
  expect(timecodeIn()).toEqual(DEFAULT_SETTINGS.timecodeIn);
});

const project = () => sampleProject(["/m/a.wav"]);

async function withChase() {
  const backend = new ChaseBackend();
  const doc = project();
  const [track] = doc.tracks;
  if (track) Object.assign(track, { frameRate: "25", offsetFrames: 90000, name: "Opening" });
  const app = await openApp(
    doc,
    backend,
    createEngineTransport(backend.audio, () => 0),
  );
  await waitFor(() => expect(app.services.transport.getState().trackId).toBe(track?.id));
  return { ...app, backend, track };
}

const bar = () => within(screen.getByTestId("transport-bar"));

test("while the engine chases, the play button says Stop chasing and stops the chase", async () => {
  const { backend, user, track } = await withChase();
  expect(bar().getByRole("button", { name: "Play" })).toBeTruthy();
  expect(screen.queryByTestId("chasing-label")).toBeNull();
  act(() =>
    backend.audio.emitTransport({
      trackId: track?.id ?? null,
      status: "playing",
      positionSamples: 4800,
      driver: "chase",
    }),
  );
  const stop = bar().getByRole("button", { name: "Stop chasing" });
  expect(screen.getByTestId("chasing-label").textContent).toBe("Chasing");
  await user.click(stop);
  expect(backend.audio.stopChasingCount()).toBe(1);
  // The saved mode is Follow now, so choosing Chase again turns it back on.
  expect(timecodeIn().mode).toBe("follow");
  // Space does the same, and neither sends a pause.
  await user.keyboard(" ");
  expect(backend.audio.stopChasingCount()).toBe(2);
  expect(backend.audio.sent.some(([name]) => name === "pause" || name === "play")).toBe(false);
  // The engine answers: back in Follow, the button is Play again.
  act(() =>
    backend.audio.emitTransport({
      trackId: track?.id ?? null,
      status: "paused",
      positionSamples: 4800,
      driver: "app",
    }),
  );
  expect(bar().getByRole("button", { name: "Play" })).toBeTruthy();
  expect(screen.queryByTestId("chasing-label")).toBeNull();
});

test("a Play still waiting for its answer does not keep the button stuck when the chase starts", async () => {
  const { backend, user, track } = await withChase();
  await user.click(bar().getByRole("button", { name: "Play" }));
  expect(bar().getByRole("button", { name: "Pause" })).toBeTruthy();
  // The engine began to chase before it applied that play: its seq is still the load's.
  act(() =>
    backend.audio.emitTransport({
      seq: 1,
      trackId: track?.id ?? null,
      status: "playing",
      positionSamples: 9600,
      driver: "chase",
    }),
  );
  expect(bar().getByRole("button", { name: "Stop chasing" })).toBeTruthy();
  await user.click(bar().getByRole("button", { name: "Stop chasing" }));
  expect(backend.audio.stopChasingCount()).toBe(1);
});

test("Stop chasing works in Show Mode", async () => {
  const { backend, user, track } = await withChase();
  await act(() => setShowMode(true));
  act(() =>
    backend.audio.emitTransport({
      trackId: track?.id ?? null,
      status: "playing",
      positionSamples: 4800,
      driver: "chase",
    }),
  );
  await user.click(bar().getByRole("button", { name: "Stop chasing" }));
  expect(backend.audio.stopChasingCount()).toBe(1);
});

test("the clock shows an IN line while the timecode in is locked or freewheeling", async () => {
  const { backend } = await withChase();
  const clock = () => screen.getByRole("timer", { name: "Timecode" });
  expect(within(clock()).queryByTestId("clock-in")).toBeNull();
  for (const state of ["noSignal", "locking", "stopped", "off"] as const) {
    act(() => backend.audio.setTimecodeIn({ state, timecode: "01:00:10:00", rate: "25" }));
    expect(within(clock()).queryByTestId("clock-in")).toBeNull();
  }
  act(() => backend.audio.setTimecodeIn({ state: "locked", timecode: "01:00:10:00", rate: "25" }));
  expect(within(clock()).getByTestId("clock-in").textContent).toBe("IN 01:00:10:00");
  act(() => backend.audio.setTimecodeIn({ state: "freewheel", timecode: "01:00:10:05" }));
  expect(within(clock()).getByTestId("clock-in").textContent).toBe("IN 01:00:10:05");
  act(() => backend.audio.setTimecodeIn({ state: "locked", timecode: null }));
  expect(within(clock()).queryByTestId("clock-in")).toBeNull();
});

test("problems with the timecode in are told on the bar", async () => {
  const { backend, track } = await withChase();
  const notice = () => screen.queryByTestId("timecode-in-notice")?.textContent ?? null;
  expect(notice()).toBeNull();
  act(() => backend.audio.setTimecodeIn({ state: "noSignal", problem: "inputDevice" }));
  expect(notice()).toBe("Cannot open the timecode input");
  act(() => backend.audio.setTimecodeIn({ problem: "portInUse" }));
  expect(notice()).toBe("Port 6454 is in use");
  act(() => backend.audio.setTimecodeIn({ state: "locked", problem: "rateMismatch", rate: "30" }));
  expect(notice()).toBe("Incoming rate (30) differs from this track (25)");
  act(() => backend.audio.setTimecodeIn({ problem: "otherTrack", otherTrackId: track?.id ?? "x" }));
  expect(notice()).toBe("Incoming timecode belongs to track Opening");
  act(() => backend.audio.setTimecodeIn({ problem: null, otherTrackId: null }));
  expect(notice()).toBeNull();
});

test("the engine's own problems are still told beside the timecode in ones", async () => {
  const { backend } = await withChase();
  act(() =>
    backend.audio.setStatus({ problem: { code: "deviceLost", message: "gone" }, device: null }),
  );
  act(() => backend.audio.setTimecodeIn({ problem: "portInUse" }));
  expect(screen.getByTestId("transport-notice").textContent).toBe(
    "Audio device disconnected: press Play once it is back",
  );
  expect(screen.getByTestId("timecode-in-notice").textContent).toBe("Port 6454 is in use");
});

const KEYS = [
  "timecodeIn.title",
  "timecodeIn.out",
  "timecodeIn.source",
  "timecodeIn.sources.disabled",
  "timecodeIn.sources.ltc",
  "timecodeIn.sources.mtc",
  "timecodeIn.sources.artnet",
  "timecodeIn.inputDevice",
  "timecodeIn.inUse",
  "timecodeIn.notOpen",
  "timecodeIn.channel",
  "timecodeIn.virtualPort",
  "timecodeIn.stream",
  "timecodeIn.streamError",
  "timecodeIn.mode",
  "timecodeIn.modes.follow",
  "timecodeIn.modes.chase",
  "timecodeIn.freewheel",
  "timecodeIn.portConflict",
  "timecodeIn.state.off",
  "timecodeIn.state.noSignal",
  "timecodeIn.state.locking",
  "timecodeIn.state.locked",
  "timecodeIn.state.freewheel",
  "timecodeIn.state.stopped",
  "timecodeIn.problem.inputDevice",
  "timecodeIn.problem.portInUse",
  "timecodeIn.problem.rateMismatch",
  "timecodeIn.problem.otherTrack",
  "timecodeIn.in",
  "timecodeIn.chasing",
  "timecodeIn.stopChasing",
];

test("every key of the timecode in exists in English and in Vietnamese", () => {
  const find = (tree: unknown, path: string): unknown =>
    path
      .split(".")
      .reduce<unknown>((node, part) => (node as Record<string, unknown> | undefined)?.[part], tree);
  for (const key of KEYS) {
    expect(typeof find(en, key), `en ${key}`).toBe("string");
    expect(typeof find(vi, key), `vi ${key}`).toBe("string");
  }
});

test("samePort ignores spaces around the name, like the Rust side", async () => {
  const { samePort } = await import("./TimecodeInSettings");
  expect(samePort(" Port A ", "Port A")).toBe(true);
  expect(samePort("Port A", "Port B")).toBe(false);
  expect(samePort(null, null)).toBe(false);
});
