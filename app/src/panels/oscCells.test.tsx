import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { MemoryAudio, MemoryBackend } from "../backend/memory";
import type { Cue, ProjectDocument } from "../backend/port";
import { useDocument } from "../document/store";
import { updateSection } from "../settings/store";
import { resetShowMode, setShowMode } from "../show/showMode";
import { openApp, sampleProject } from "../test/app";
import { cueOf } from "../test/cues";
import { createEngineTransport } from "../transport/engine";

class FakeResizeObserver {
  observe() {}
  unobserve() {}
  disconnect() {}
}

class OscBackend extends MemoryBackend {
  override readonly audio: MemoryAudio = new MemoryAudio();
}

beforeEach(() => {
  vi.stubGlobal("ResizeObserver", FakeResizeObserver);
  Element.prototype.scrollIntoView = () => {};
  resetShowMode();
});

function project(more: Partial<Cue> = {}): ProjectDocument {
  const base = sampleProject(["/music/song.wav"]);
  return { ...base, cues: [cueOf(base, "a", 30, 0, more)] };
}

async function show(doc = project(), columns = ["osc", "command"]) {
  const backend = new OscBackend();
  const app = await openApp(
    doc,
    backend,
    createEngineTransport(backend.audio, () => 0),
  );
  await act(() =>
    updateSection("cues", {
      columns: [
        { id: "number", shown: true },
        { id: "fade", shown: true },
        { id: "note", shown: true },
        { id: "trigger", shown: false },
        { id: "osc", shown: columns.includes("osc") },
        { id: "command", shown: columns.includes("command") },
      ],
    }),
  );
  return { ...app, backend, grid: screen.getByRole("grid", { name: "Cues" }) };
}

const cellOf = (grid: HTMLElement, id: string, name: string) =>
  grid.querySelector<HTMLElement>(`[data-cue-id="${id}"] [data-cell="${name}"]`) as HTMLElement;
const cue = () => useDocument.getState().document.cues.find((one) => one.id === "a") as Cue;
const headers = (grid: HTMLElement) =>
  within(grid)
    .getAllByRole("columnheader")
    .map((header) => header.textContent);

test("OSC and COMMAND are columns of their own, off at first", async () => {
  const { grid } = await show(project(), []);
  expect(headers(grid)).toEqual(["TIME", "CUE", "CUE TYPE", "LABEL", "FADE", "NOTE"]);
  await act(() =>
    updateSection("cues", {
      columns: [
        { id: "number", shown: true },
        { id: "fade", shown: true },
        { id: "note", shown: true },
        { id: "trigger", shown: false },
        { id: "osc", shown: true },
        { id: "command", shown: true },
      ],
    }),
  );
  expect(headers(grid)).toEqual([
    "TIME",
    "CUE",
    "CUE TYPE",
    "LABEL",
    "FADE",
    "NOTE",
    "OSC",
    "COMMAND",
  ]);
});

test("a cell is edited in place and saved as one step that undo takes back", async () => {
  const { grid, user } = await show();
  const steps = useDocument.getState().history.past.length;
  await user.dblClick(cellOf(grid, "a", "osc"));
  const input = within(grid).getByRole("textbox", { name: "OSC" });
  await user.clear(input);
  await user.type(input, '/cue/1/start "x"{Enter}');
  expect(cue().osc).toBe('/cue/1/start "x"');
  expect(useDocument.getState().history.past).toHaveLength(steps + 1);
  expect(cellOf(grid, "a", "osc").textContent).toBe('/cue/1/start "x"');
  act(() => useDocument.getState().undo());
  expect(cue().osc).toBe("");

  await user.dblClick(cellOf(grid, "a", "command"));
  const command = within(grid).getByRole("textbox", { name: "COMMAND" });
  await user.type(command, "go 5{Enter}");
  expect(cue().command).toBe("go 5");
});

test("a message that does not read gets a red edge and says where and why", async () => {
  const { grid } = await show(project({ osc: "/a 1,5" }));
  const td = cellOf(grid, "a", "osc");
  expect(td.getAttribute("data-invalid")).toBe("true");
  expect(td.getAttribute("title")).toBe(
    "Character 4: this looks like a number but is not one (use a dot: 1.5)",
  );
  expect(cellOf(grid, "a", "command").getAttribute("data-invalid")).toBeNull();
});

test("a message that does not read keeps saying why while it is edited", async () => {
  const { grid, user } = await show(project({ osc: "/a 1,5" }));
  await user.dblClick(cellOf(grid, "a", "osc"));
  expect(within(grid).getByRole("textbox", { name: "OSC" })).toBeTruthy();
  expect(cellOf(grid, "a", "osc").getAttribute("title")).toBe(
    "Character 4: this looks like a number but is not one (use a dot: 1.5)",
  );
});

test("a message that reads, and an empty one, have no red edge", async () => {
  const { grid } = await show(project({ osc: "/a 1.5" }));
  expect(cellOf(grid, "a", "osc").getAttribute("data-invalid")).toBeNull();
  act(() => useDocument.getState().setCueOsc("a", ""));
  expect(cellOf(grid, "a", "osc").getAttribute("data-invalid")).toBeNull();
});

test("names in braces do not make a message wrong", async () => {
  const { grid } = await show(project({ osc: "/cue/{CueID}/start {CueLabel} {PositionSeconds}" }));
  expect(cellOf(grid, "a", "osc").getAttribute("data-invalid")).toBeNull();
});

test("a message that does not read is not sent", async () => {
  const { backend, user, grid } = await show();
  const track = useDocument.getState().document.tracks[0]?.id ?? "";
  await user.dblClick(cellOf(grid, "a", "osc"));
  await user.type(within(grid).getByRole("textbox", { name: "OSC" }), "/a 1,5{Enter}");
  expect(cue().osc).toBe("/a 1,5");
  await waitFor(() => expect(backend.audio.oscEvents.get(track)).toBeDefined());
  expect(backend.audio.oscEvents.get(track)).toEqual([]);
  await user.dblClick(cellOf(grid, "a", "osc"));
  const input = within(grid).getByRole("textbox", { name: "OSC" });
  await user.clear(input);
  await user.type(input, "/a 1.5{Enter}");
  await waitFor(() =>
    expect(backend.audio.oscEvents.get(track)?.map((e) => e.text)).toEqual(["/a 1.5"]),
  );
});

test("while a cell is open the person is told what is wrong with it", async () => {
  const { grid, user } = await show();
  await user.dblClick(cellOf(grid, "a", "osc"));
  const input = within(grid).getByRole("textbox", { name: "OSC" });
  await user.type(input, '/a x"y');
  expect(within(grid).getByRole("status").textContent).toBe(
    "Character 5: a quote is in the middle of a word",
  );
  await user.clear(input);
  await user.type(input, "/a 1");
  expect(within(grid).queryByRole("status")).toBeNull();
});

test("a text of more than 512 characters is refused with the reason, and the cell stays open", async () => {
  const { grid, user } = await show();
  await user.dblClick(cellOf(grid, "a", "osc"));
  const input = within(grid).getByRole("textbox", { name: "OSC" });
  fireEvent.change(input, { target: { value: `/a ${"x".repeat(600)}` } });
  await user.keyboard("{Enter}");
  expect(within(grid).getByRole("alert").textContent).toBe("512 characters at most");
  expect(cue().osc).toBe("");
  expect(within(grid).getByRole("textbox", { name: "OSC" })).toBeTruthy();
});

test("an empty OSC cell shows the message of the cue's type, dimmed", async () => {
  const doc = project();
  const typed = {
    ...doc,
    cueTypes: doc.cueTypes.map((type, i) => (i === 0 ? { ...type, osc: "/type/go" } : type)),
  };
  const { grid } = await show(typed);
  const td = cellOf(grid, "a", "osc");
  const inherited = td.querySelector(".cue-list-inherited");
  expect(inherited?.textContent).toBe("/type/go");
  expect(inherited?.getAttribute("title")).toBe("/type/go\nFrom its cue type");
  // The cue's own message takes its place.
  act(() => useDocument.getState().setCueOsc("a", "/own"));
  expect(td.querySelector(".cue-list-inherited")).toBeNull();
  expect(td.textContent).toBe("/own");
});

test("a message of the type that does not read is red too", async () => {
  const doc = project();
  const typed = {
    ...doc,
    cueTypes: doc.cueTypes.map((type, i) => (i === 0 ? { ...type, osc: "go" } : type)),
  };
  const { grid } = await show(typed);
  expect(cellOf(grid, "a", "osc").getAttribute("data-invalid")).toBe("true");
});

test("Show Mode keeps the cells shut, and shows them as they were", async () => {
  const { grid, user } = await show(project({ osc: "/a 1" }));
  await act(() => setShowMode(true));
  await user.dblClick(cellOf(grid, "a", "osc"));
  expect(within(grid).queryByRole("textbox", { name: "OSC" })).toBeNull();
  await user.dblClick(cellOf(grid, "a", "command"));
  expect(within(grid).queryByRole("textbox", { name: "COMMAND" })).toBeNull();
  expect(cellOf(grid, "a", "osc").textContent).toBe("/a 1");
});

test("a locked type keeps the cells of its cues shut", async () => {
  const doc = project({ osc: "/a 1" });
  const locked = {
    ...doc,
    cueTypes: doc.cueTypes.map((type, i) => (i === 0 ? { ...type, locked: true } : type)),
  };
  const { grid, user } = await show(locked);
  await user.dblClick(cellOf(grid, "a", "osc"));
  const input = within(grid).queryByRole("textbox", { name: "OSC" });
  if (input) {
    await user.clear(input);
    await user.type(input, "/b{Enter}");
  }
  expect(cue().osc).toBe("/a 1");
});

test("Tab goes from cell to cell through the new columns", async () => {
  const { grid, user } = await show();
  await user.dblClick(cellOf(grid, "a", "note"));
  await user.keyboard("{Tab}");
  expect(within(grid).getByRole("textbox", { name: "OSC" })).toBeTruthy();
  await user.keyboard("{Tab}");
  expect(within(grid).getByRole("textbox", { name: "COMMAND" })).toBeTruthy();
});
