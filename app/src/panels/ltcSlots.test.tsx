import { act, screen, waitFor, within } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import { MemoryAudio, MemoryBackend } from "../backend/memory";
import {
  type AudioDevice,
  type AudioPort,
  DEFAULT_SETTINGS,
  type EngineStatus,
  type LtcSlotStatus,
  type Settings,
} from "../backend/port";
import en from "../i18n/en.json";
import vi from "../i18n/vi.json";
import { useSettings } from "../settings/store";
import { resetShowMode, setShowMode, watchPlayback } from "../show/showMode";
import { openApp, sampleProject, startApp as start } from "../test/app";

const SCARLETT = { name: "Scarlett 4i4", channels: 4, sampleRate: 48000 };
const FOCUSRITE = { name: "Focusrite 2i2", channels: 2, sampleRate: 44100 };
const RUNNING: EngineStatus = {
  device: SCARLETT,
  problem: null,
  mtc: { state: "off", message: null },
  artnet: { state: "off", message: null },
  virtualMidi: true,
  timecodeIn: { state: "off", rate: null, timecode: null, problem: null, otherTrackId: null },
};
const OFF: LtcSlotStatus = { state: "off", device: null, lastChannels: null };

class SlotBackend extends MemoryBackend {
  deviceList: AudioDevice[] = [
    { name: "Speakers", channels: 2, isDefault: true },
    { name: "Scarlett 4i4", channels: 4, isDefault: false },
    { name: "Focusrite 2i2", channels: 2, isDefault: false },
    { name: "Behringer 8", channels: 8, isDefault: false },
  ];
  readonly engine = new MemoryAudio();
  override readonly audio: AudioPort = Object.assign(this.engine, {
    devices: async () => this.deviceList,
  });
}

// The status goes through the engine, as it does in the app, so that nothing overwrites it.
let current: MemoryAudio | null = null;
const heard = {
  setState: ({ status }: { status: EngineStatus }) => current?.setStatus(status),
};

function startApp(backend: MemoryBackend, language: "en" | "vi" = "en") {
  current = backend instanceof SlotBackend ? backend.engine : null;
  return start(backend, language);
}

async function playingInShowMode() {
  watchPlayback(() => true);
  await setShowMode(true);
}

afterEach(() => {
  resetShowMode();
});

async function openAudio(
  slots: Partial<Settings["audioOutput"]["ltcSlots"][number]>[] = [],
  status: EngineStatus = RUNNING,
  audioOutput: Partial<Settings["audioOutput"]> = {},
  before?: () => void | Promise<void>,
) {
  const backend = new SlotBackend();
  const ltcSlots = DEFAULT_SETTINGS.audioOutput.ltcSlots.map((slot, index) => ({
    ...slot,
    ...slots[index],
  }));
  await backend.saveSettings({
    ...structuredClone(DEFAULT_SETTINGS),
    audioOutput: { ...DEFAULT_SETTINGS.audioOutput, ...audioOutput, ltcSlots },
  });
  const app = await startApp(backend);
  await act(async () => {
    await before?.();
    backend.engine.setStatus(status);
  });
  await app.user.keyboard("{Control>},{/Control}");
  const dialog = within(await screen.findByRole("dialog", { name: "Settings" }));
  await app.user.click(dialog.getByRole("tab", { name: "Audio Output" }));
  return { ...app, dialog, engine: backend.engine };
}

const saved = () => useSettings.getState().settings.audioOutput;
const select = (dialog: ReturnType<typeof within>, name: string) =>
  dialog.getByRole("combobox", { name }) as HTMLSelectElement;
const optionTexts = (element: HTMLSelectElement) =>
  [...element.options].map((option) => option.textContent);

test("shows three slots: the music device and two for LTC", async () => {
  const { dialog } = await openAudio();
  expect(dialog.getByRole("group", { name: "Slot 1" })).toBeTruthy();
  expect(dialog.getByRole("group", { name: "Slot 2" })).toBeTruthy();
  expect(dialog.getByRole("group", { name: "Slot 3" })).toBeTruthy();
  // Slot 1 is the control it was: the same label and the same routing table.
  expect(select(dialog, "Output device").value).toBe("");
  expect(dialog.getByRole("combobox", { name: "Channel 1" })).toBeTruthy();
  for (const n of [2, 3]) {
    expect(
      (dialog.getByRole("checkbox", { name: `Use slot ${n}` }) as HTMLInputElement).checked,
    ).toBe(false);
    expect(select(dialog, `Slot ${n} device`).value).toBe("");
    expect(dialog.getByRole("textbox", { name: `Slot ${n} delay (ms)` })).toBeTruthy();
  }
});

test("slot 1 still saves its device and routing as before", async () => {
  const { dialog, user } = await openAudio();
  await user.selectOptions(select(dialog, "Output device"), "Scarlett 4i4");
  expect(saved().device).toBe("Scarlett 4i4");
  await user.selectOptions(dialog.getByRole("combobox", { name: "Channel 3" }), "ltc");
  expect(saved().routes["Scarlett 4i4"]).toEqual(["left", "right", "ltc", "mute"]);
});

test("turning a slot on and choosing its device are saved on that slot only", async () => {
  const { dialog, user } = await openAudio();
  await user.click(dialog.getByRole("checkbox", { name: "Use slot 3" }));
  await user.selectOptions(select(dialog, "Slot 3 device"), "Focusrite 2i2");
  expect(saved().ltcSlots).toEqual([
    DEFAULT_SETTINGS.audioOutput.ltcSlots[0],
    { enabled: true, device: "Focusrite 2i2", delayMs: 0, music: false },
  ]);
  await user.selectOptions(select(dialog, "Slot 3 device"), "");
  expect(saved().ltcSlots[1]?.device).toBeNull();
});

test("a device the other LTC slot uses cannot be chosen, until that slot moves", async () => {
  const { dialog, user } = await openAudio([{ enabled: true, device: "Focusrite 2i2" }]);
  const option = (n: 2 | 3, name: string) =>
    [...select(dialog, `Slot ${n} device`).options].find((one) => one.value === name);
  expect(option(3, "Focusrite 2i2")?.disabled).toBe(true);
  expect(option(3, "Focusrite 2i2")?.textContent).toBe("Focusrite 2i2 (used by slot 2)");
  // The music device stays a choice: it becomes "Same device as slot 1".
  expect(option(3, "Scarlett 4i4")?.disabled).toBe(false);
  expect(option(2, "Focusrite 2i2")?.disabled).toBe(false);
  await user.selectOptions(select(dialog, "Slot 2 device"), "Behringer 8");
  expect(option(3, "Focusrite 2i2")?.disabled).toBe(false);
  expect(option(3, "Behringer 8")?.disabled).toBe(true);
  await user.selectOptions(select(dialog, "Slot 3 device"), "Focusrite 2i2");
  expect(saved().ltcSlots[1]?.device).toBe("Focusrite 2i2");
});

test("the channels of slot 2 offer only Mute and LTC, all muted at first", async () => {
  const { dialog, user } = await openAudio([{ enabled: true, device: "Behringer 8" }]);
  const rows = dialog.getByRole("group", { name: "Slot 2" });
  const channels = within(rows).getAllByRole("combobox", {
    name: /^Slot 2 channel \d$|^Slot 2 channel \d\d$/,
  });
  expect(channels).toHaveLength(8);
  for (const channel of channels) {
    expect(optionTexts(channel as HTMLSelectElement)).toEqual(["Mute", "LTC"]);
    expect((channel as HTMLSelectElement).value).toBe("mute");
  }
  await user.selectOptions(within(rows).getByRole("combobox", { name: "Slot 2 channel 7" }), "ltc");
  expect(saved().routes["Behringer 8"]).toEqual([
    "mute",
    "mute",
    "mute",
    "mute",
    "mute",
    "mute",
    "ltc",
    "mute",
  ]);
});

test("a saved routing with music on a channel shows that channel as Mute in slot 2", async () => {
  const { dialog } = await openAudio([{ enabled: true, device: "Focusrite 2i2" }], RUNNING, {
    routes: { "Focusrite 2i2": ["left", "ltc"] },
  });
  expect(select(dialog, "Slot 2 channel 1").value).toBe("mute");
  expect(select(dialog, "Slot 2 channel 2").value).toBe("ltc");
});

test("a channel changed without music keeps what is saved for the others", async () => {
  const { dialog, user } = await openAudio([{ enabled: true, device: "Focusrite 2i2" }], RUNNING, {
    routes: { "Focusrite 2i2": ["left", "ltc"] },
  });
  await user.selectOptions(select(dialog, "Slot 2 channel 2"), "mute");
  expect(saved().routes["Focusrite 2i2"]).toEqual(["left", "mute"]);
});

test("Play music is off at first, and on it offers every source of slot 1", async () => {
  const { dialog, user } = await openAudio([{ enabled: true, device: "Focusrite 2i2" }], RUNNING, {
    routes: { "Focusrite 2i2": ["left", "ltc"] },
  });
  const music = dialog.getByRole("checkbox", { name: "Play music on slot 2" }) as HTMLInputElement;
  expect(music.checked).toBe(false);
  expect(
    within(dialog.getByRole("group", { name: "Slot 2" })).getByText("Play music"),
  ).toBeTruthy();
  await user.click(music);
  expect(saved().ltcSlots[0]?.music).toBe(true);
  expect(saved().ltcSlots[1]?.music).toBe(false);
  const first = select(dialog, "Slot 2 channel 1");
  expect(optionTexts(first)).toEqual([
    "Mute",
    "Track Audio Left",
    "Track Audio Right",
    "Track Audio Mono",
    "LTC",
  ]);
  // What was saved for the device shows again, now that the slot may play it.
  expect(first.value).toBe("left");
  await user.selectOptions(select(dialog, "Slot 2 channel 2"), "right");
  expect(saved().routes["Focusrite 2i2"]).toEqual(["left", "right"]);

  await user.click(music);
  expect(saved().ltcSlots[0]?.music).toBe(false);
  expect(optionTexts(select(dialog, "Slot 2 channel 1"))).toEqual(["Mute", "LTC"]);
  expect(select(dialog, "Slot 2 channel 1").value).toBe("mute");
});

test("a slot that plays music shows Mute where nothing is saved", async () => {
  const { dialog } = await openAudio([{ enabled: true, device: "Behringer 8", music: true }]);
  expect(select(dialog, "Slot 2 channel 8").value).toBe("mute");
});

test("a slot with Play music on and no music channel says why it plays no music", async () => {
  const { dialog, user } = await openAudio([
    { enabled: true, device: "Focusrite 2i2", music: true },
    { enabled: true, device: "Behringer 8" },
  ]);
  expect(dialog.getByTestId("slot-2-no-music").textContent).toBe(
    "Slot 2 plays no music: set one of its channels to Track Audio Left, Right or Mono",
  );
  expect(dialog.queryByTestId("slot-3-no-music")).toBeNull();
  await user.selectOptions(select(dialog, "Slot 2 channel 2"), "mono");
  await waitFor(() => expect(dialog.queryByTestId("slot-2-no-music")).toBeNull());
  await user.selectOptions(select(dialog, "Slot 2 channel 2"), "ltc");
  expect(dialog.getByTestId("slot-2-no-music")).toBeTruthy();
});

test("music saved only past the device's channels is told as no music", async () => {
  const { dialog } = await openAudio(
    [{ enabled: true, device: "Focusrite 2i2", music: true }],
    RUNNING,
    { routes: { "Focusrite 2i2": ["ltc", "mute", "left"] } },
  );
  expect(dialog.getByTestId("slot-2-no-music")).toBeTruthy();
});

test("in Show Mode while playing, Play music asks first and Cancel changes nothing", async () => {
  const { dialog, user } = await openAudio(
    [{ enabled: true, device: "Focusrite 2i2" }],
    RUNNING,
    { routes: { "Focusrite 2i2": ["left", "right"] } },
    playingInShowMode,
  );
  await user.click(dialog.getByRole("checkbox", { name: "Play music on slot 2" }));
  const question = await screen.findByRole("dialog", {
    name: "Change the music on this device while playing?",
  });
  expect(question.textContent).toContain(
    "Music turned off fades out at once; music turned on comes in after about a second at the earliest.",
  );
  await user.click(within(question).getByRole("button", { name: "Cancel" }));
  expect(saved().ltcSlots[0]?.music).toBe(false);
  await user.click(dialog.getByRole("checkbox", { name: "Play music on slot 2" }));
  await user.click(
    within(
      await screen.findByRole("dialog", {
        name: "Change the music on this device while playing?",
      }),
    ).getByRole("button", { name: "Change" }),
  );
  await waitFor(() => expect(saved().ltcSlots[0]?.music).toBe(true));
});

test("a saved Play music is shown ticked, on its slot only", async () => {
  const backend = new SlotBackend();
  await backend.saveSettings({
    ...structuredClone(DEFAULT_SETTINGS),
    audioOutput: {
      ...DEFAULT_SETTINGS.audioOutput,
      ltcSlots: [
        { enabled: true, device: "Focusrite 2i2", delayMs: 3, music: true },
        { enabled: false, device: null, delayMs: 0, music: false },
      ],
    },
  });
  const app = await startApp(backend);
  await app.user.keyboard("{Control>},{/Control}");
  const dialog = within(await screen.findByRole("dialog", { name: "Settings" }));
  await app.user.click(dialog.getByRole("tab", { name: "Audio Output" }));
  expect(
    (dialog.getByRole("checkbox", { name: "Play music on slot 2" }) as HTMLInputElement).checked,
  ).toBe(true);
  expect(
    (dialog.getByRole("checkbox", { name: "Play music on slot 3" }) as HTMLInputElement).checked,
  ).toBe(false);
});

test("the added delay and a slot that cannot keep up show only when the engine says so", async () => {
  const music = { enabled: true, device: "Focusrite 2i2", music: true };
  const { dialog, engine } = await openAudio([music, { enabled: true, device: "Behringer 8" }]);
  expect(dialog.queryByTestId("output-delay")).toBeNull();
  expect(dialog.queryByTestId("slot-2-behind")).toBeNull();
  const behind: LtcSlotStatus = {
    state: "running",
    device: FOCUSRITE,
    lastChannels: 2,
    behind: true,
  };
  act(() => engine.setStatus({ ...RUNNING, outputDelayMs: 18, ltcSlots: [behind, { ...behind }] }));
  expect(dialog.getByTestId("output-delay").textContent).toBe(
    "Every output plays 18 ms later so that slots 2 and 3 keep up.",
  );
  expect(dialog.getByTestId("slot-2-behind").textContent).toBe(
    "The music is silent: this device cannot keep up with slot 1 · the LTC still plays",
  );
  // Slot 3 plays no music, so nothing of it is silent.
  expect(dialog.queryByTestId("slot-3-behind")).toBeNull();
});

test("while playing, a slot behind or joining says when its music comes in", async () => {
  const music = { enabled: true, device: "Focusrite 2i2", music: true };
  const { dialog, engine, services } = await openAudio([music]);
  const behind: LtcSlotStatus = {
    state: "running",
    device: FOCUSRITE,
    lastChannels: 2,
    behind: true,
  };
  act(() => {
    engine.setStatus({ ...RUNNING, outputDelayMs: 42, ltcSlots: [behind, OFF] });
    services.transport.load({
      id: "a",
      sampleRate: 48000,
      frames: 480000,
      preRollSamples: 0,
      mediaPath: null,
      frameRate: "25",
      offsetFrames: 0,
      ltcChannels: [],
      mainGainDb: 0,
      aux: [null, null],
    });
    services.transport.play();
  });
  expect(dialog.getByTestId("slot-2-behind").textContent).toBe(
    "Slot 2's music is silent until the shared delay (now 42 ms) covers this device, at the next stop at the earliest · the LTC still plays",
  );
  act(() =>
    engine.setStatus({
      ltcSlots: [{ ...behind, behind: false, joining: true }, OFF],
    }),
  );
  expect(dialog.queryByTestId("slot-2-behind")).toBeNull();
  expect(dialog.getByTestId("slot-2-joining").textContent).toBe(
    "Slot 2's music comes in after about a second, or at the next stop if this device needs more delay · the LTC still plays",
  );
  act(() => engine.setStatus({ ltcSlots: [behind, OFF] }));
  act(() => services.transport.pause());
  expect(dialog.getByTestId("slot-2-behind").textContent).toBe(
    "The music is silent: this device cannot keep up with slot 1 · the LTC still plays",
  );
  expect(dialog.queryByTestId("slot-2-joining")).toBeNull();
});

test("the delay is held between -250 and 250 and saved on release", async () => {
  const { dialog, user } = await openAudio([{ enabled: true, device: "Focusrite 2i2" }]);
  const delay = dialog.getByRole("textbox", { name: "Slot 2 delay (ms)" });
  await user.clear(delay);
  await user.type(delay, "40{Enter}");
  expect(saved().ltcSlots[0]?.delayMs).toBe(40);
  await user.clear(delay);
  await user.type(delay, "900{Enter}");
  expect(saved().ltcSlots[0]?.delayMs).toBe(250);
  expect((delay as HTMLInputElement).value).toBe("250");
  await user.clear(delay);
  await user.type(delay, "-1000{Enter}");
  expect(saved().ltcSlots[0]?.delayMs).toBe(-250);
  await user.clear(delay);
  await user.type(delay, "abc{Enter}");
  expect(saved().ltcSlots[0]?.delayMs).toBe(-250);
  expect((delay as HTMLInputElement).value).toBe("-250");
});

function slotLine(dialog: ReturnType<typeof within>, n: number, word = "Slot") {
  return within(dialog.getByRole("group", { name: `${word} ${n}` })).queryByTestId(
    `slot-${n}-status`,
  );
}

test("each slot says in the words of CuePoints whether its device is there", async () => {
  const { dialog, engine } = await openAudio([
    { enabled: true, device: "Scarlett 4i4" },
    { enabled: true, device: "Focusrite 2i2" },
  ]);
  // The engine has not said anything about the slots yet: nothing is guessed.
  expect(slotLine(dialog, 2)).toBeNull();
  act(() => {
    engine.setLtcSlotState(0, { state: "running", device: SCARLETT, lastChannels: 4 });
    engine.setLtcSlotState(1, { state: "lost", lastChannels: 2 });
  });
  expect(slotLine(dialog, 2)?.textContent).toBe("Connected · 4 output channels");
  expect(slotLine(dialog, 3)?.textContent).toBe("Not connected · last seen with 2 channels");
});

test("a slot that could not be opened says so, not that it was last seen", async () => {
  const { dialog } = await openAudio([{}, { enabled: true, device: "Focusrite 2i2" }]);
  for (const lastChannels of [null, 2]) {
    act(() => {
      heard.setState({
        status: { ...RUNNING, ltcSlots: [OFF, { state: "failed", device: null, lastChannels }] },
      });
    });
    expect(slotLine(dialog, 3)?.textContent).toBe(
      "Could not open the device · Cuebo tries again every second",
    );
  }
  act(() => {
    heard.setState({
      status: { ...RUNNING, ltcSlots: [OFF, { state: "lost", device: null, lastChannels: 2 }] },
    });
  });
  expect(slotLine(dialog, 3)?.textContent).toBe("Not connected · last seen with 2 channels");
});

test("a slot with no device says so, and a lost one that was never open does not guess", async () => {
  const { dialog } = await openAudio([{}, { enabled: true, device: "Focusrite 2i2" }]);
  expect(slotLine(dialog, 2)?.textContent).toBe("No device");
  act(() => {
    heard.setState({
      status: {
        ...RUNNING,
        ltcSlots: [OFF, { state: "lost", device: null, lastChannels: null }],
      },
    });
  });
  expect(slotLine(dialog, 3)?.textContent).toBe("Not connected");
});

test("a lost slot keeps its channel table", async () => {
  const { dialog } = await openAudio(
    [{ enabled: true, device: "Unplugged 6" }],
    { ...RUNNING, ltcSlots: [{ state: "lost", device: null, lastChannels: 6 }, OFF] },
    { routes: { "Unplugged 6": ["mute", "ltc", "mute", "mute", "mute", "mute"] } },
  );
  expect(select(dialog, "Slot 2 channel 2").value).toBe("ltc");
  expect(dialog.getByRole("combobox", { name: "Slot 2 channel 6" })).toBeTruthy();
  // The device list does not have it, and the select still names it.
  const device = select(dialog, "Slot 2 device");
  expect(device.value).toBe("Unplugged 6");
  expect(optionTexts(device)).toContain("Unplugged 6 (not connected)");
});

test("a slot's device open under another label is shown as connected under the name chosen", async () => {
  const { dialog } = await openAudio([{ enabled: true, device: "Behringer 8 (id2)" }], {
    ...RUNNING,
    ltcSlots: [
      {
        state: "running",
        device: { name: "Behringer 8", channels: 8, sampleRate: 48000 },
        lastChannels: 8,
      },
      OFF,
    ],
  });
  const device = select(dialog, "Slot 2 device");
  expect(device.value).toBe("Behringer 8 (id2)");
  expect(optionTexts(device)).toContain("Behringer 8 (id2) (8 ch)");
  expect(optionTexts(device)).not.toContain("Behringer 8 (id2) (not connected)");
});

// Slot 1 opened it while the system still numbered it; the list no longer does.
test("a slot on slot 1's device, open under a name no longer listed, is shown as connected", async () => {
  const { dialog } = await openAudio(
    [{ enabled: true, device: "USB Audio (id1)" }],
    {
      ...RUNNING,
      device: { name: "USB Audio (id1)", channels: 4, sampleRate: 48000 },
      musicSlot: { state: "running", wanted: "USB Audio (id1)", lastChannels: 4 },
      ltcSlots: [{ state: "sameAsMusic", device: null, lastChannels: null }, OFF],
    },
    { device: "USB Audio (id1)" },
  );
  const device = select(dialog, "Slot 2 device");
  expect(device.value).toBe("USB Audio (id1)");
  expect(optionTexts(device)).toContain("USB Audio (id1) (4 ch)");
  expect(optionTexts(device)).not.toContain("USB Audio (id1) (not connected)");
});

test("a slot on slot 1's device is not connected while slot 1 waits for it", async () => {
  const { dialog } = await openAudio(
    [{ enabled: true, device: "USB Audio (id1)" }],
    {
      ...RUNNING,
      device: null,
      musicSlot: { state: "notConnected", wanted: "USB Audio (id1)", lastChannels: 4 },
      // As the engine says it: the slot is held for slot 1, which waits for the device.
      ltcSlots: [{ state: "sameAsMusic", device: null, lastChannels: null }, OFF],
    },
    { device: "USB Audio (id1)" },
  );
  expect(optionTexts(select(dialog, "Slot 2 device"))).toContain("USB Audio (id1) (not connected)");
});

test("the same device as slot 1 is explained, and its table is not shown twice", async () => {
  const { dialog } = await openAudio(
    [{ enabled: true, device: "Scarlett 4i4" }],
    {
      ...RUNNING,
      ltcSlots: [{ state: "sameAsMusic", device: null, lastChannels: null }, OFF],
    },
    { device: "Scarlett 4i4" },
  );
  expect(slotLine(dialog, 2)?.textContent).toBe("Same device as slot 1: set LTC on its channels");
  expect(dialog.queryByRole("combobox", { name: "Slot 2 channel 1" })).toBeNull();
});

test("a slot on the device of slot 1 names its meter's channels as slot 1 routes them", async () => {
  const { dialog, engine } = await openAudio(
    [{ enabled: true, device: "Scarlett 4i4" }],
    {
      ...RUNNING,
      ltcSlots: [{ state: "sameAsMusic", device: null, lastChannels: null }, OFF],
    },
    { device: "Scarlett 4i4", routes: { "Scarlett 4i4": ["left", "right", "ltc", "mute"] } },
  );
  act(() =>
    engine.emitMeters([
      { slot: 1, live: true, peaks: [0, 0, 0, 0] },
      { slot: 2, live: true, peaks: [0, 0, 0, 0] },
    ]),
  );
  const strip = within(dialog.getByTestId("meter-slot-2"));
  expect(strip.getAllByRole("meter").map((meter) => meter.getAttribute("aria-label"))).toEqual([
    "Channel 1, Left",
    "Channel 2, Right",
    "Channel 3, LTC",
    "Channel 4, Mute",
  ]);
});

test("a slot on the device of slot 1 back under another label reads slot 1's saved routing", async () => {
  const { dialog, engine } = await openAudio(
    [{ enabled: true, device: "USB Audio (id1)" }],
    {
      ...RUNNING,
      device: { name: "USB Audio", channels: 4, sampleRate: 48000 },
      musicSlot: { state: "running", wanted: "USB Audio (id1)", lastChannels: 4 },
      ltcSlots: [{ state: "sameAsMusic", device: null, lastChannels: null }, OFF],
    },
    { device: "USB Audio (id1)", routes: { "USB Audio (id1)": ["left", "right", "ltc", "mute"] } },
  );
  act(() =>
    engine.emitMeters([
      { slot: 1, live: true, peaks: [0, 0, 0, 0] },
      { slot: 2, live: true, peaks: [0, 0, 0, 0] },
    ]),
  );
  const strip = within(dialog.getByTestId("meter-slot-2"));
  expect(strip.getAllByRole("meter").map((meter) => meter.getAttribute("aria-label"))).toEqual([
    "Channel 1, Left",
    "Channel 2, Right",
    "Channel 3, LTC",
    "Channel 4, Mute",
  ]);
});

test("the bottom bar says in red when a slot's device is lost or failed", async () => {
  const backend = new SlotBackend();
  current = backend.engine;
  await openApp(sampleProject(["/music/song.wav"]), backend);
  const notice = () => screen.queryByTestId("ltc-slot-notice");
  act(() => heard.setState({ status: RUNNING }));
  expect(notice()).toBeNull();
  act(() =>
    heard.setState({
      status: {
        ...RUNNING,
        ltcSlots: [{ state: "running", device: FOCUSRITE, lastChannels: 2 }, OFF],
      },
    }),
  );
  expect(notice()).toBeNull();
  act(() =>
    heard.setState({
      status: { ...RUNNING, ltcSlots: [OFF, { state: "lost", device: null, lastChannels: 2 }] },
    }),
  );
  expect(notice()?.textContent).toBe("LTC device disconnected");
  expect(notice()?.getAttribute("title")).toBe("LTC device disconnected\nSlot 3");
  act(() =>
    heard.setState({
      status: {
        ...RUNNING,
        ltcSlots: [
          { state: "failed", device: null, lastChannels: null },
          { state: "lost", device: null, lastChannels: 2 },
        ],
      },
    }),
  );
  expect(notice()?.getAttribute("title")).toBe("LTC device disconnected\nSlot 2, Slot 3");
  act(() => heard.setState({ status: { ...RUNNING, ltcSlots: [OFF, OFF] } }));
  expect(notice()).toBeNull();
});

async function openWithSlots(
  slots: Partial<Settings["audioOutput"]["ltcSlots"][number]>[],
  routes: Settings["audioOutput"]["routes"],
  language: "en" | "vi" = "en",
) {
  const backend = new SlotBackend();
  await backend.saveSettings({
    ...structuredClone(DEFAULT_SETTINGS),
    language: language === "vi" ? "vi" : null,
    audioOutput: {
      ...DEFAULT_SETTINGS.audioOutput,
      routes,
      ltcSlots: DEFAULT_SETTINGS.audioOutput.ltcSlots.map((slot, index) => ({
        ...slot,
        ...slots[index],
      })),
    },
  });
  backend.seedProject("/shows/a.cuebo", sampleProject(["/music/song.wav"]));
  const app = await startApp(backend, language);
  await act(() => app.services.lifecycle.openProject("/shows/a.cuebo"));
}

const lostSlots = (lastChannels: (number | null)[]) =>
  act(() =>
    heard.setState({
      status: {
        ...RUNNING,
        ltcSlots: [0, 1].map((index) => {
          const channels = lastChannels[index];
          return channels === undefined
            ? OFF
            : { state: "lost", device: null, lastChannels: channels };
        }),
      },
    }),
  );

test("a lost slot that plays music is named, with its music, in the bottom bar", async () => {
  await openWithSlots(
    [
      { enabled: true, device: "Focusrite 2i2", music: true },
      { enabled: true, device: "MOTU M4", music: false },
    ],
    // Music routes saved but Play music off: the engine is sent its LTC channels only.
    { "Focusrite 2i2": ["left", "right"], "MOTU M4": ["left", "ltc"] },
  );
  const notice = () => screen.getByTestId("ltc-slot-notice");
  act(() =>
    heard.setState({
      status: {
        ...RUNNING,
        ltcSlots: [{ state: "lost", device: null, lastChannels: 2 }, OFF],
      },
    }),
  );
  expect(notice().textContent).toBe("Slot 2 device disconnected: its music and LTC stopped");
  lostSlots([2, 4]);
  expect(notice().textContent).toBe(
    "Slot 2 device disconnected: its music and LTC stopped · LTC device disconnected",
  );
  expect(notice().getAttribute("title")).toBe(`${notice().textContent}\nSlot 2, Slot 3`);
  act(() =>
    heard.setState({
      status: { ...RUNNING, ltcSlots: [OFF, { state: "failed", device: null, lastChannels: 4 }] },
    }),
  );
  expect(notice().textContent).toBe("LTC device disconnected");
});

test("a lost music slot with no music channel it had keeps the LTC notice", async () => {
  await openWithSlots([{ enabled: true, device: "Focusrite 2i2", music: true }], {
    "Focusrite 2i2": ["ltc", "left"],
  });
  lostSlots([1]);
  expect(screen.getByTestId("ltc-slot-notice").textContent).toBe("LTC device disconnected");
  lostSlots([null]);
  expect(screen.getByTestId("ltc-slot-notice").textContent).toBe(
    "Slot 2 device disconnected: its music and LTC stopped",
  );
});

test("a lost music slot reads in Vietnamese", async () => {
  await openWithSlots(
    [{ enabled: true, device: "Focusrite 2i2", music: true }],
    { "Focusrite 2i2": ["left", "right"] },
    "vi",
  );
  lostSlots([2]);
  expect(screen.getByTestId("ltc-slot-notice").textContent).toBe(
    "Thiết bị khe 2 đã ngắt: nhạc và LTC của khe đã dừng",
  );
});

test("Show Mode does not hide the notice", async () => {
  const backend = new SlotBackend();
  current = backend.engine;
  await openApp(sampleProject(["/music/song.wav"]), backend);
  await act(() => setShowMode(true));
  act(() =>
    heard.setState({
      status: { ...RUNNING, ltcSlots: [{ state: "lost", device: null, lastChannels: 4 }, OFF] },
    }),
  );
  expect(screen.getByTestId("ltc-slot-notice").textContent).toBe("LTC device disconnected");
});

test("in Show Mode while playing, changing slot 2 asks first and Cancel changes nothing", async () => {
  const { dialog, user } = await openAudio(
    [{ enabled: true, device: "Focusrite 2i2" }],
    RUNNING,
    {},
    playingInShowMode,
  );
  await user.click(dialog.getByRole("checkbox", { name: "Use slot 2" }));
  const question = await screen.findByRole("dialog", {
    name: "Change the LTC device while playing?",
  });
  await user.click(within(question).getByRole("button", { name: "Cancel" }));
  expect(saved().ltcSlots[0]?.enabled).toBe(true);
  await user.selectOptions(select(dialog, "Slot 2 device"), "Scarlett 4i4");
  await user.click(
    within(
      await screen.findByRole("dialog", { name: "Change the LTC device while playing?" }),
    ).getByRole("button", { name: "Change" }),
  );
  await waitFor(() => expect(saved().ltcSlots[0]?.device).toBe("Scarlett 4i4"));
});

test("with music on, changing a channel or the device asks the music question", async () => {
  const { dialog, user } = await openAudio(
    [{ enabled: true, device: "Focusrite 2i2", music: true }],
    RUNNING,
    {},
    playingInShowMode,
  );
  await user.selectOptions(select(dialog, "Slot 2 channel 1"), "left");
  const question = await screen.findByRole("dialog", {
    name: "Change the music on this device while playing?",
  });
  await user.click(within(question).getByRole("button", { name: "Change" }));
  await waitFor(() => expect(saved().routes["Focusrite 2i2"]).toEqual(["left", "mute"]));
  await user.selectOptions(select(dialog, "Slot 2 device"), "Behringer 8");
  expect(
    await screen.findByRole("dialog", { name: "Change the music on this device while playing?" }),
  ).toBeTruthy();
});

test("with music on, each change of the slot says what the music does", async () => {
  const { dialog, user } = await openAudio(
    [{ enabled: true, device: "Focusrite 2i2", music: true }],
    RUNNING,
    { routes: { "Focusrite 2i2": ["left", "right"], "Behringer 8": ["left"] } },
    playingInShowMode,
  );
  const answer = async (says: string) => {
    const question = await screen.findByRole("dialog", {
      name: "Change the music on this device while playing?",
    });
    expect(question.textContent).toContain(says);
    await user.click(within(question).getByRole("button", { name: "Cancel" }));
  };
  await user.selectOptions(select(dialog, "Slot 2 channel 1"), "mono");
  await answer(
    "Music taken off its last channel fades out at once; any other change of a channel is heard at once, and music on a device that had no music channel comes in after about a second at the earliest.",
  );
  await user.selectOptions(select(dialog, "Slot 2 device"), "Behringer 8");
  await answer(
    "The old device stops its music and LTC at once; on the new one the music comes in after about a second at the earliest.",
  );
  await user.click(dialog.getByRole("checkbox", { name: "Use slot 2" }));
  await answer(
    "A slot turned off stops its music and LTC at once; a slot turned on plays its LTC at once and its music after about a second at the earliest.",
  );
  const delay = dialog.getByRole("textbox", { name: "Slot 2 delay (ms)" });
  await user.clear(delay);
  await user.type(delay, "40{Enter}");
  await answer("The music and the LTC on this device jump to the new delay at once.");
  expect(saved().ltcSlots[0]).toMatchObject({ enabled: true, device: "Focusrite 2i2", delayMs: 0 });
});

test("with music on, a slot that plays nothing asks the LTC question", async () => {
  const LTC = "Change the LTC device while playing?";
  const MUSIC = "Change the music on this device while playing?";
  const { dialog, user } = await openAudio(
    [
      { enabled: false, device: "Focusrite 2i2", music: true },
      { enabled: true, device: null, music: true },
    ],
    RUNNING,
    { routes: { "Focusrite 2i2": ["left", "right"], "Behringer 8": ["left"] } },
    playingInShowMode,
  );
  const asked = async (name: string) => {
    const question = await screen.findByRole("dialog", { name });
    await user.click(within(question).getByRole("button", { name: "Cancel" }));
  };
  await user.selectOptions(select(dialog, "Slot 2 channel 1"), "mono");
  await asked(LTC);
  // Turned on, the slot plays its music.
  await user.click(dialog.getByRole("checkbox", { name: "Use slot 2" }));
  await asked(MUSIC);
  await user.click(dialog.getByRole("checkbox", { name: "Use slot 3" }));
  await asked(LTC);
  // A device for a slot that is on brings its music in.
  await user.selectOptions(select(dialog, "Slot 3 device"), "Behringer 8");
  await asked(MUSIC);
  const delay = dialog.getByRole("textbox", { name: "Slot 2 delay (ms)" });
  await user.clear(delay);
  await user.type(delay, "40{Enter}");
  await asked(LTC);
  expect(saved().ltcSlots.map((slot) => [slot.enabled, slot.device, slot.delayMs])).toEqual([
    [false, "Focusrite 2i2", 0],
    [true, null, 0],
  ]);
});

test("with music on, a slot with no music channel asks the LTC question", async () => {
  const LTC = "Change the LTC device while playing?";
  const { dialog, user } = await openAudio(
    [{ enabled: true, device: "Focusrite 2i2", music: true }],
    RUNNING,
    { routes: { "Focusrite 2i2": ["ltc", "mute"] } },
    playingInShowMode,
  );
  const asked = async (name: string) => {
    const question = await screen.findByRole("dialog", { name });
    await user.click(within(question).getByRole("button", { name: "Cancel" }));
  };
  await user.click(dialog.getByRole("checkbox", { name: "Use slot 2" }));
  await asked(LTC);
  await user.selectOptions(select(dialog, "Slot 2 device"), "Behringer 8");
  await asked(LTC);
  await user.selectOptions(select(dialog, "Slot 2 channel 2"), "ltc");
  await asked(LTC);
  const delay = dialog.getByRole("textbox", { name: "Slot 2 delay (ms)" });
  await user.clear(delay);
  await user.type(delay, "40{Enter}");
  await asked(LTC);
  await user.click(dialog.getByRole("checkbox", { name: "Play music on slot 2" }));
  await waitFor(() => expect(saved().ltcSlots[0]?.music).toBe(false));
  expect(saved().ltcSlots[0]).toMatchObject({ enabled: true, device: "Focusrite 2i2", delayMs: 0 });
});

test("a slot on slot 1's device asks the LTC question: slot 1 plays the music there", async () => {
  const LTC = "Change the LTC device while playing?";
  const { dialog, user } = await openAudio(
    [{ enabled: true, device: "Scarlett 4i4", music: true }],
    { ...RUNNING, ltcSlots: [{ state: "sameAsMusic", device: null, lastChannels: null }, OFF] },
    { device: "Scarlett 4i4", routes: { "Scarlett 4i4": ["left", "right", "ltc", "mute"] } },
    playingInShowMode,
  );
  const asked = async (name: string) => {
    const question = await screen.findByRole("dialog", { name });
    await user.click(within(question).getByRole("button", { name: "Cancel" }));
  };
  await user.click(dialog.getByRole("checkbox", { name: "Use slot 2" }));
  await asked(LTC);
  await user.selectOptions(select(dialog, "Slot 2 device"), "Focusrite 2i2");
  await asked(LTC);
  const delay = dialog.getByRole("textbox", { name: "Slot 2 delay (ms)" });
  await user.clear(delay);
  await user.type(delay, "40{Enter}");
  await asked(LTC);
  await user.click(dialog.getByRole("checkbox", { name: "Play music on slot 2" }));
  await waitFor(() => expect(saved().ltcSlots[0]?.music).toBe(false));
  expect(saved().ltcSlots[0]).toMatchObject({ enabled: true, device: "Scarlett 4i4", delayMs: 0 });
});

test("a device taken from a slot or given to one says what happens to the music and the old LTC", async () => {
  const { dialog, user } = await openAudio(
    [
      { enabled: true, device: "Focusrite 2i2", music: true },
      { enabled: true, device: null, music: true },
    ],
    RUNNING,
    {
      routes: {
        "Focusrite 2i2": ["left", "right"],
        "Behringer 8": ["left"],
        "Scarlett 4i4": ["left", "right", "ltc", "mute"],
      },
    },
    playingInShowMode,
  );
  const answer = async (says: string, never: string) => {
    const question = await screen.findByRole("dialog", {
      name: "Change the music on this device while playing?",
    });
    expect(question.textContent).toContain(says);
    expect(question.textContent).not.toContain(never);
    await user.click(within(question).getByRole("button", { name: "Cancel" }));
  };
  const stops = "The old device stops its music and LTC at once.";
  await user.selectOptions(select(dialog, "Slot 2 device"), "");
  await answer(stops, "new one");
  // Slot 1 plays the music on its own device, not again for slot 2.
  await user.selectOptions(select(dialog, "Slot 2 device"), "Scarlett 4i4");
  await answer(stops, "new one");
  await user.selectOptions(select(dialog, "Slot 3 device"), "Behringer 8");
  await answer(
    "Any LTC the slot played on its old device stops at once; on the new one the music comes " +
      "in after about a second at the earliest.",
    "stops its music",
  );
  expect(saved().ltcSlots.map((slot) => slot.device)).toEqual(["Focusrite 2i2", null]);
});

test("a slot moved from slot 1's device to a device it plays music on is told as music coming in", async () => {
  const { dialog, user } = await openAudio(
    [{ enabled: true, device: "Scarlett 4i4", music: true }],
    RUNNING,
    { routes: { "Behringer 8": ["left"] } },
    playingInShowMode,
  );
  await user.selectOptions(select(dialog, "Slot 2 device"), "Behringer 8");
  const question = await screen.findByRole("dialog", {
    name: "Change the music on this device while playing?",
  });
  expect(question.textContent).toContain("Any LTC the slot played on its old device");
  expect(question.textContent).not.toContain("stops its music");
});

test("Play music on a slot that is off or has no device changes without a question", async () => {
  const { dialog, user } = await openAudio(
    [{ enabled: false, device: "Focusrite 2i2" }],
    RUNNING,
    {},
    playingInShowMode,
  );
  await user.click(dialog.getByRole("checkbox", { name: "Play music on slot 2" }));
  await user.click(dialog.getByRole("checkbox", { name: "Play music on slot 3" }));
  expect(saved().ltcSlots.map((slot) => slot.music)).toEqual([true, true]);
  expect(
    screen.queryByRole("dialog", { name: "Change the music on this device while playing?" }),
  ).toBeNull();
});

test("in Show Mode with nothing playing, Play music changes without a question", async () => {
  const { dialog, user } = await openAudio(
    [{ enabled: true, device: "Focusrite 2i2" }],
    RUNNING,
    {},
    () => setShowMode(true).then(() => undefined),
  );
  await user.click(dialog.getByRole("checkbox", { name: "Play music on slot 2" }));
  expect(saved().ltcSlots[0]?.music).toBe(true);
});

test("it does not ask when Show Mode is off, or when nothing is playing", async () => {
  const off = await openAudio([{ enabled: true, device: "Focusrite 2i2" }], RUNNING, {}, () => {
    watchPlayback(() => true);
  });
  await off.user.click(off.dialog.getByRole("checkbox", { name: "Use slot 2" }));
  expect(saved().ltcSlots[0]?.enabled).toBe(false);
  expect(screen.queryByRole("dialog", { name: "Change the LTC device while playing?" })).toBeNull();
});

test("in Show Mode with nothing playing, a slot changes without a question", async () => {
  const { dialog, user } = await openAudio(
    [{ enabled: true, device: "Focusrite 2i2" }],
    RUNNING,
    {},
    () => setShowMode(true).then(() => undefined),
  );
  await user.click(dialog.getByRole("checkbox", { name: "Use slot 2" }));
  expect(saved().ltcSlots[0]?.enabled).toBe(false);
});

test("slot 1 changes in Show Mode while playing as they did, without this question", async () => {
  const { dialog, user } = await openAudio([], RUNNING, {}, playingInShowMode);
  await user.selectOptions(select(dialog, "Output device"), "Speakers");
  expect(saved().device).toBe("Speakers");
  expect(screen.queryByRole("dialog", { name: "Change the LTC device while playing?" })).toBeNull();
});

test("Restore Defaults leaves the LTC slots as they are", async () => {
  const { dialog, user } = await openAudio([
    { enabled: true, device: "Focusrite 2i2", delayMs: 8 },
  ]);
  await user.click(dialog.getByRole("button", { name: "Restore Defaults" }));
  expect(saved().ltcSlots[0]).toEqual({
    enabled: true,
    device: "Focusrite 2i2",
    delayMs: 8,
    music: false,
  });
});

test("without an engine the slots are off too", async () => {
  const backend = new MemoryBackend();
  const app = await startApp(backend);
  await app.user.keyboard("{Control>},{/Control}");
  const dialog = within(await screen.findByRole("dialog", { name: "Settings" }));
  await app.user.click(dialog.getByRole("tab", { name: "Audio Output" }));
  expect((dialog.getByRole("checkbox", { name: "Use slot 2" }) as HTMLInputElement).disabled).toBe(
    true,
  );
  expect(select(dialog, "Slot 3 device").disabled).toBe(true);
});

test("in Vietnamese the slots read in Vietnamese", async () => {
  const backend = new SlotBackend();
  await backend.saveSettings({
    ...structuredClone(DEFAULT_SETTINGS),
    language: "vi",
  });
  const app = await startApp(backend, "vi");
  act(() =>
    heard.setState({
      status: {
        ...RUNNING,
        ltcSlots: [{ state: "running", device: SCARLETT, lastChannels: 4 }, OFF],
      },
    }),
  );
  await app.user.keyboard("{Control>},{/Control}");
  const dialog = within(await screen.findByRole("dialog"));
  await app.user.click(dialog.getByRole("tab", { name: "Đầu ra âm thanh" }));
  expect(dialog.getByRole("group", { name: "Khe 2" })).toBeTruthy();
  expect(dialog.getByRole("checkbox", { name: "Phát nhạc trên khe 2" })).toBeTruthy();
  expect(dialog.getByRole("textbox", { name: "Độ trễ khe 2 (ms)" })).toBeTruthy();
  expect(slotLine(dialog, 2, "Khe")?.textContent).toBe("Đã kết nối · 4 kênh ra");
  expect(slotLine(dialog, 3, "Khe")?.textContent).toBe("Không có thiết bị");
});

test("every new text exists in English and in Vietnamese", () => {
  const keys = [
    ["settings", "audio", "slot"],
    ["settings", "audio", "slotUse"],
    ["settings", "audio", "slotDevice"],
    ["settings", "audio", "slotNone"],
    ["settings", "audio", "slotDelay"],
    ["settings", "audio", "slotChannel"],
    ["settings", "audio", "slotStatus", "connected"],
    ["settings", "audio", "slotStatus", "lost"],
    ["settings", "audio", "slotStatus", "lostUnknown"],
    ["settings", "audio", "slotStatus", "failed"],
    ["settings", "audio", "slotStatus", "none"],
    ["settings", "audio", "slotStatus", "same"],
    ["transport", "ltcLost"],
    ["showMode", "ltcTitle"],
    ["showMode", "ltcBody"],
    ["showMode", "ltcChange"],
    ["showMode", "slotMusicTitle"],
    ["showMode", "slotMusicBody"],
    ["showMode", "slotEnabledBody"],
    ["showMode", "slotDeviceBody"],
    ["showMode", "slotDeviceOffBody"],
    ["showMode", "slotDeviceOnBody"],
    ["showMode", "slotChannelBody"],
    ["showMode", "slotDelayBody"],
    ["settings", "audio", "slotStatus", "joining"],
    ["settings", "audio", "slotStatus", "noMusic"],
    ["settings", "audio", "slotMusic"],
    ["settings", "audio", "slotMusicOn"],
    ["settings", "audio", "outputDelay"],
    ["settings", "audio", "slotStatus", "behind"],
  ];
  const read = (tree: unknown, path: string[]) =>
    path.reduce<unknown>((node, key) => (node as Record<string, unknown> | undefined)?.[key], tree);
  for (const path of keys) {
    expect(typeof read(en, path), path.join(".")).toBe("string");
    expect(typeof read(vi, path), path.join(".")).toBe("string");
  }
});

test("the transport bar has a thin meter of slot 1, one bar per channel that plays", async () => {
  const backend = new SlotBackend();
  current = backend.engine;
  await openApp(sampleProject(["/music/a.wav"]), backend);
  act(() => backend.engine.setStatus(RUNNING));
  const bar = within(screen.getByTestId("transport-bar")).getByTestId("meter-slot-1");
  expect(bar.dataset.compact).toBe("true");
  expect(within(bar).getAllByRole("meter")).toHaveLength(2);
  expect(within(bar).queryByText("Left")).toBeNull();
});

test("Audio Settings has a meter for each slot in use, its channels named by the routing", async () => {
  const slot2: LtcSlotStatus = { state: "running", device: FOCUSRITE, lastChannels: null };
  const { dialog } = await openAudio([{ enabled: true, device: "Focusrite 2i2" }], {
    ...RUNNING,
    ltcSlots: [slot2, OFF],
  });
  // Slot 1 is the Scarlett with the default routing; its channels are named after it.
  const music = within(dialog.getByTestId("meter-slot-1"));
  expect(music.getAllByRole("meter").map((one) => one.getAttribute("aria-label"))).toEqual([
    "Channel 1, Left",
    "Channel 2, Right",
    "Channel 3, Mute",
    "Channel 4, Mute",
  ]);
  expect(music.getByText("Left")).toBeTruthy();
  const ltc = within(dialog.getByTestId("meter-slot-2"));
  expect(ltc.getAllByRole("meter")).toHaveLength(2);
  // Slot 3 is not in use: no meter.
  expect(dialog.queryByTestId("meter-slot-3")).toBeNull();
});
