import { act, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { MemoryAudio, MemoryBackend } from "../backend/memory";
import { DEFAULT_SETTINGS, type OscDestination, type OscSettings } from "../backend/port";
import { useSettings } from "../settings/store";
import { resetShowMode, setShowMode } from "../show/showMode";
import { openApp, sampleProject } from "../test/app";
import { createEngineTransport } from "../transport/engine";

class OscBackend extends MemoryBackend {
  override readonly audio: MemoryAudio = new MemoryAudio();
}

class FakeResizeObserver {
  observe() {}
  unobserve() {}
  disconnect() {}
}

beforeEach(() => {
  vi.stubGlobal("ResizeObserver", FakeResizeObserver);
  resetShowMode();
});

const osc = () => useSettings.getState().settings.osc;
const destination = (name: string, over: Partial<OscDestination> = {}): OscDestination => ({
  name,
  host: "10.0.0.9",
  port: 53000,
  interface: null,
  offsetMs: 0,
  ...over,
});

async function openSettings(patch: Partial<OscSettings> = {}, backend = new OscBackend()) {
  backend.audio.interfaces = [
    { name: "eth0", address: "10.0.0.5", broadcast: "10.0.0.255" },
    { name: "wlan0", address: "192.168.1.20", broadcast: "192.168.1.255" },
  ];
  await backend.saveSettings({
    ...structuredClone(DEFAULT_SETTINGS),
    osc: { ...structuredClone(DEFAULT_SETTINGS.osc), ...patch },
  });
  const app = await openApp(
    sampleProject(["/m/a.wav"]),
    backend,
    createEngineTransport(backend.audio, () => 0),
  );
  await app.user.keyboard("{Control>},{/Control}");
  const dialog = within(await screen.findByRole("dialog", { name: "Settings" }));
  await app.user.click(dialog.getByRole("tab", { name: "OSC" }));
  // The interfaces are asked for once the section is open.
  await waitFor(() =>
    expect(
      (dialog.getByRole("combobox", { name: "Listen on" }) as HTMLSelectElement).options,
    ).toHaveLength(3),
  );
  return { ...app, backend, dialog };
}

const box = (scope: ReturnType<typeof within>, name: string) =>
  scope.getByRole("checkbox", { name }) as HTMLInputElement;
const field = (scope: ReturnType<typeof within>, name: string) =>
  scope.getByRole("textbox", { name }) as HTMLInputElement;
const group = (scope: ReturnType<typeof within>, name: string) =>
  within(scope.getByRole("group", { name }));

test("the section starts with nothing sent, nothing listened to, and port 8000", async () => {
  const { dialog } = await openSettings();
  expect(box(dialog, "Send OSC").checked).toBe(false);
  expect(box(dialog, "Send status").checked).toBe(false);
  expect(dialog.getByText(/No destination yet/)).toBeTruthy();
  expect(box(dialog, "Listen for commands").checked).toBe(false);
  expect(field(dialog, "Listening port").value).toBe("8000");
  const listenOn = dialog.getByRole("combobox", { name: "Listen on" }) as HTMLSelectElement;
  expect(listenOn.value).toBe("");
  expect([...listenOn.options].map((option) => option.textContent)).toEqual([
    "This computer only",
    "eth0 (10.0.0.5)",
    "wlan0 (192.168.1.20)",
  ]);
  expect(
    dialog.getByText(
      "IPv4 addresses, separated by commas. Empty: commands are taken from every computer that can reach the interface chosen above.",
    ),
  ).toBeTruthy();
});

test("Send OSC, the loop state and Listen are saved", async () => {
  const { dialog, user } = await openSettings();
  await user.click(box(dialog, "Send OSC"));
  expect(osc().send).toBe(true);
  await user.click(box(dialog, "Send status"));
  expect(osc().sendState).toBe(true);
  await user.click(box(dialog, "Listen for commands"));
  expect(osc().listen.enabled).toBe(true);
});

test("a destination is added with a name that is free, and has its fields", async () => {
  const { dialog, user } = await openSettings();
  await user.click(dialog.getByRole("button", { name: "Add destination" }));
  expect(osc().destinations).toEqual([
    { name: "Destination 1", host: "127.0.0.1", port: 9000, interface: null, offsetMs: 0 },
  ]);
  await user.click(dialog.getByRole("button", { name: "Add destination" }));
  expect(osc().destinations.map((one) => one.name)).toEqual(["Destination 1", "Destination 2"]);
  const first = group(dialog, "Destination 1");
  expect(field(first, "Name").value).toBe("Destination 1");
  expect(field(first, "IP address").value).toBe("127.0.0.1");
  expect(field(first, "Port").value).toBe("9000");
  expect(field(first, "Offset (ms)").value).toBe("0");
  const network = first.getByRole("combobox", { name: "Network interface" }) as HTMLSelectElement;
  expect([...network.options].map((option) => option.textContent)).toEqual([
    "Automatic",
    "eth0 (10.0.0.5)",
    "wlan0 (192.168.1.20)",
  ]);
});

test("a destination is edited, field by field, when the field is left", async () => {
  const { dialog, user } = await openSettings({ destinations: [destination("QLab")] });
  const qlab = group(dialog, "Destination 1");
  await user.clear(field(qlab, "Name"));
  await user.type(field(qlab, "Name"), "Show control{Enter}");
  await user.clear(field(qlab, "IP address"));
  await user.type(field(qlab, "IP address"), "192.168.1.50");
  await user.tab();
  await user.clear(field(qlab, "Port"));
  await user.type(field(qlab, "Port"), "53001");
  await user.tab();
  await user.clear(field(qlab, "Offset (ms)"));
  await user.type(field(qlab, "Offset (ms)"), "40");
  await user.tab();
  await user.selectOptions(qlab.getByRole("combobox", { name: "Network interface" }), "eth0");
  expect(osc().destinations).toEqual([
    {
      name: "Show control",
      host: "192.168.1.50",
      port: 53001,
      interface: "eth0",
      offsetMs: 40,
    },
  ]);
});

test("the offset is held between -250 and 250", async () => {
  const { dialog, user } = await openSettings({ destinations: [destination("QLab")] });
  const offset = field(group(dialog, "Destination 1"), "Offset (ms)");
  await user.clear(offset);
  await user.type(offset, "900");
  await user.tab();
  expect(osc().destinations[0]?.offsetMs).toBe(250);
  await user.clear(offset);
  await user.type(offset, "-900");
  await user.tab();
  expect(osc().destinations[0]?.offsetMs).toBe(-250);
  await user.clear(offset);
  await user.type(offset, "abc");
  await user.tab();
  expect(offset.value).toBe("-250");
});

test("a wrong name, host or port is told in its field and not saved", async () => {
  const { dialog, user } = await openSettings({
    destinations: [destination("QLab"), destination("Eos", { port: 53002 })],
  });
  const first = group(dialog, "Destination 1");
  const type = async (name: string, text: string) => {
    const input = field(first, name);
    await user.clear(input);
    if (text) await user.type(input, text);
    await user.tab();
  };
  await type("Name", "");
  expect(first.getByText("Give the destination a name")).toBeTruthy();
  await type("Name", "eos");
  expect(first.getByText("Another destination has this name")).toBeTruthy();
  await type("Name", "a]b");
  expect(first.getByText("The name cannot hold [ or ]")).toBeTruthy();
  await type("IP address", "10.0.0");
  expect(first.getByText("Enter an IPv4 address, for example 192.168.1.50")).toBeTruthy();
  await type("Port", "70000");
  expect(first.getByText("The port is a number from 1 to 65535")).toBeTruthy();
  await type("Port", "0");
  expect(first.getByText("The port is a number from 1 to 65535")).toBeTruthy();
  expect(osc().destinations[0]).toEqual(destination("QLab"));
  // A good value clears the message and is saved.
  await type("Port", "53005");
  expect(first.queryByText("The port is a number from 1 to 65535")).toBeNull();
  expect(osc().destinations[0]?.port).toBe(53005);
});

test("at most five destinations can be added", async () => {
  const { dialog, user } = await openSettings();
  const add = dialog.getByRole("button", { name: "Add destination" }) as HTMLButtonElement;
  for (let i = 0; i < 5; i++) await user.click(add);
  expect(osc().destinations).toHaveLength(5);
  expect(add.disabled).toBe(true);
  expect(dialog.getByText("At most 5 destinations.")).toBeTruthy();
  await user.click(add);
  expect(osc().destinations).toHaveLength(5);
});

test("a destination is removed, and the others keep their place", async () => {
  const { dialog, user } = await openSettings({
    destinations: [destination("A"), destination("B"), destination("C")],
  });
  await user.click(dialog.getByRole("button", { name: "Remove B" }));
  expect(osc().destinations.map((one) => one.name)).toEqual(["A", "C"]);
});

test("a destination cannot send to the address and port Cuebo listens on", async () => {
  const { dialog, user } = await openSettings({ destinations: [destination("Loop")] });
  const loop = group(dialog, "Destination 1");
  await user.clear(field(loop, "IP address"));
  await user.type(field(loop, "IP address"), "127.0.0.1");
  await user.tab();
  await user.clear(field(loop, "Port"));
  await user.type(field(loop, "Port"), "8000");
  await user.tab();
  expect(
    loop.getByText("This is where Cuebo listens: it would hear its own messages"),
  ).toBeTruthy();
  // The host was saved, since 127.0.0.1 on port 53000 is not Cuebo; the port was refused.
  expect(osc().destinations[0]).toMatchObject({ host: "127.0.0.1" });
  expect(osc().destinations[0]?.port).toBe(53000);
});

test("nor to the address of the interface it listens on", async () => {
  const { dialog, user } = await openSettings({
    destinations: [destination("Loop", { host: "10.0.0.5", port: 9100 })],
    listen: { enabled: true, interface: "eth0", port: 8000, allowed: [] },
  });
  const loop = group(dialog, "Destination 1");
  await user.clear(field(loop, "Port"));
  await user.type(field(loop, "Port"), "8000");
  await user.tab();
  expect(
    loop.getByText("This is where Cuebo listens: it would hear its own messages"),
  ).toBeTruthy();
  expect(osc().destinations[0]?.port).toBe(9100);
  // Another port on that address is fine, and so is that port on another address.
  await user.clear(field(loop, "Port"));
  await user.type(field(loop, "Port"), "8001");
  await user.tab();
  expect(osc().destinations[0]?.port).toBe(8001);
});

test("the listening port and interface cannot be moved onto a destination", async () => {
  const { dialog, user } = await openSettings({
    destinations: [destination("Local", { host: "127.0.0.1", port: 9000 })],
  });
  const port = field(dialog, "Listening port");
  await user.clear(port);
  await user.type(port, "9000");
  await user.tab();
  expect(
    dialog.getByText("A destination sends to this address and port: it would be heard here"),
  ).toBeTruthy();
  expect(osc().listen.port).toBe(8000);
  await user.clear(port);
  await user.type(port, "9001");
  await user.tab();
  expect(osc().listen.port).toBe(9001);
  expect(
    dialog.queryByText("A destination sends to this address and port: it would be heard here"),
  ).toBeNull();
});

test("the listening port is a number from 1 to 65535", async () => {
  const { dialog, user } = await openSettings();
  const port = field(dialog, "Listening port");
  await user.clear(port);
  await user.type(port, "99999");
  await user.tab();
  expect(dialog.getByText("The port is a number from 1 to 65535")).toBeTruthy();
  expect(osc().listen.port).toBe(8000);
});

test("the interface to listen on is chosen from the list", async () => {
  const { dialog, user } = await openSettings();
  await user.selectOptions(dialog.getByRole("combobox", { name: "Listen on" }), "eth0");
  expect(osc().listen.interface).toBe("eth0");
  await user.selectOptions(
    dialog.getByRole("combobox", { name: "Listen on" }),
    "This computer only",
  );
  expect(osc().listen.interface).toBeNull();
});

test("the allowed senders are a list of IPv4 addresses, and empty is everyone", async () => {
  const { dialog, user } = await openSettings();
  const allowed = field(dialog, "Allowed senders");
  await user.type(allowed, "10.0.0.7, 10.0.0.8 ,10.0.0.7");
  await user.tab();
  expect(osc().listen.allowed).toEqual(["10.0.0.7", "10.0.0.8"]);
  await user.clear(allowed);
  await user.type(allowed, "10.0.0.7, nobody");
  await user.tab();
  expect(
    dialog.getByText("Each sender must be an IPv4 address, for example 192.168.1.50"),
  ).toBeTruthy();
  expect(osc().listen.allowed).toEqual(["10.0.0.7", "10.0.0.8"]);
  await user.clear(allowed);
  await user.tab();
  expect(osc().listen.allowed).toEqual([]);
});

test("an allowed sender in the file that is no address is shown with the reason", async () => {
  const error = "Each sender must be an IPv4 address, for example 192.168.1.50";
  const { dialog, user } = await openSettings({
    listen: { enabled: true, interface: null, port: 8000, allowed: ["10.0.0.7", "console.local"] },
  });
  const allowed = field(dialog, "Allowed senders");
  expect(allowed.value).toBe("10.0.0.7, console.local");
  expect(dialog.getByText(error)).toBeTruthy();
  expect(allowed.getAttribute("aria-invalid")).toBe("true");
  await user.clear(allowed);
  await user.type(allowed, "10.0.0.7");
  await user.tab();
  expect(dialog.queryByText(error)).toBeNull();
  expect(osc().listen.allowed).toEqual(["10.0.0.7"]);
});

test("what the engine says is shown beside each destination and the listener", async () => {
  const { dialog, backend } = await openSettings({
    destinations: [destination("QLab"), destination("Eos")],
    listen: { enabled: true, interface: null, port: 8000, allowed: [] },
  });
  act(() =>
    backend.audio.setStatus({
      osc: {
        out: [
          { name: "QLab", state: "sending", sent: 5, missed: 1 },
          { name: "Eos", state: "failed", sent: 0, missed: 3 },
        ],
        in: {
          state: "listening",
          problem: null,
          received: 7,
          dropped: 2,
          lastCommand: "/cuebo/cue/next",
        },
      },
    }),
  );
  const qlab = group(dialog, "Destination 1");
  expect(qlab.getByTestId("osc-out-state").textContent).toBe("Sending");
  expect(qlab.getByText("5 sent, 1 not sent")).toBeTruthy();
  expect(group(dialog, "Destination 2").getByTestId("osc-out-state").textContent).toBe("Failed");
  expect(dialog.getByTestId("osc-in-state").textContent).toBe("Listening");
  expect(dialog.getByText("7 received, 2 dropped")).toBeTruthy();
  expect(dialog.getByText("Last command: /cuebo/cue/next")).toBeTruthy();
  act(() =>
    backend.audio.setStatus({
      osc: {
        out: [],
        in: { state: "failed", problem: "portInUse", received: 0, dropped: 0, lastCommand: null },
      },
    }),
  );
  expect(dialog.getByTestId("osc-in-state").textContent).toBe("Failed");
  expect(dialog.getByText("Port 8000 is in use")).toBeTruthy();
});

test("without a status each part says it is off", async () => {
  const { dialog } = await openSettings({ destinations: [destination("QLab")] });
  expect(group(dialog, "Destination 1").getByTestId("osc-out-state").textContent).toBe("Off");
  expect(dialog.getByTestId("osc-in-state").textContent).toBe("Off");
});

test("Show Mode shuts the destinations, the interface, the port and the switches", async () => {
  const { dialog, user } = await openSettings({ destinations: [destination("QLab")] });
  await user.click(dialog.getByRole("button", { name: "Done" }));
  await act(() => setShowMode(true));
  await user.keyboard("{Control>},{/Control}");
  const again = within(await screen.findByRole("dialog", { name: "Settings" }));
  await user.click(again.getByRole("tab", { name: "OSC" }));
  await waitFor(() =>
    expect(
      (again.getByRole("combobox", { name: "Listen on" }) as HTMLSelectElement).options,
    ).toHaveLength(3),
  );
  const qlab = group(again, "Destination 1");
  for (const name of ["Name", "IP address", "Port", "Offset (ms)"]) {
    expect(field(qlab, name).disabled, name).toBe(true);
  }
  expect(
    (qlab.getByRole("combobox", { name: "Network interface" }) as HTMLSelectElement).disabled,
  ).toBe(true);
  expect((again.getByRole("button", { name: "Remove QLab" }) as HTMLButtonElement).disabled).toBe(
    true,
  );
  expect(
    (again.getByRole("button", { name: "Add destination" }) as HTMLButtonElement).disabled,
  ).toBe(true);
  expect(box(again, "Send OSC").disabled).toBe(true);
  expect(box(again, "Send status").disabled).toBe(true);
  expect(box(again, "Listen for commands").disabled).toBe(true);
  expect((again.getByRole("combobox", { name: "Listen on" }) as HTMLSelectElement).disabled).toBe(
    true,
  );
  expect(field(again, "Listening port").disabled).toBe(true);
  expect(field(again, "Allowed senders").disabled).toBe(true);
});

test("Restore Defaults empties the section", async () => {
  const { dialog, user } = await openSettings({
    send: true,
    destinations: [destination("QLab")],
    listen: { enabled: true, interface: "eth0", port: 9100, allowed: ["10.0.0.7"] },
  });
  await user.click(dialog.getByRole("button", { name: "Restore Defaults" }));
  expect(osc()).toEqual(DEFAULT_SETTINGS.osc);
});

const bar = () => within(screen.getByTestId("transport-bar"));

test("Mute OSC sits by Mute LTC, is pressed when muted, and is saved", async () => {
  const { user } = await openSettings();
  await user.keyboard("{Escape}");
  const mute = bar().getByRole("button", { name: "Mute OSC" });
  expect(mute.getAttribute("aria-pressed")).toBe("false");
  const ltc = bar().getByRole("button", { name: "Mute LTC" });
  expect(ltc.nextElementSibling).toBe(mute);
  await user.click(mute);
  expect(osc().muted).toBe(true);
  expect(bar().getByRole("button", { name: "Mute OSC" }).getAttribute("aria-pressed")).toBe("true");
  await user.click(bar().getByRole("button", { name: "Mute OSC" }));
  expect(osc().muted).toBe(false);
});

test("Mute OSC works in Show Mode", async () => {
  const { user } = await openSettings();
  await user.keyboard("{Escape}");
  await act(() => setShowMode(true));
  await user.click(bar().getByRole("button", { name: "Mute OSC" }));
  expect(osc().muted).toBe(true);
});

test("without an engine Mute OSC is there and shut, as Mute LTC is", async () => {
  await openApp(sampleProject(["/m/a.wav"]), new MemoryBackend());
  expect((bar().getByRole("button", { name: "Mute OSC" }) as HTMLButtonElement).disabled).toBe(
    true,
  );
});
