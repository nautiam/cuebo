import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { MemoryBackend } from "../backend/memory";
import type { Cue, ProjectDocument } from "../backend/port";
import { useCueSession } from "../cues/session";
import { useDocument } from "../document/store";
import { updateSection } from "../settings/store";
import { resetShowMode, setShowMode } from "../show/showMode";
import { openApp, sampleProject } from "../test/app";
import { createMockTransport } from "../transport/mock";

class FakeResizeObserver {
  observe() {}
  unobserve() {}
  disconnect() {}
}

beforeEach(() => {
  vi.stubGlobal("ResizeObserver", FakeResizeObserver);
  resetShowMode();
});

type Row = [id: string, frame: number, extra?: Partial<Cue>];

function project(rows: Row[]): ProjectDocument {
  const base = sampleProject(["/music/song.wav"]);
  const cues: Cue[] = rows.map(([id, frame, extra = {}]) => ({
    id,
    trackId: base.tracks[0]?.id ?? "",
    frame,
    typeId: base.cueTypes[0]?.id ?? "",
    label: "",
    number: null,
    fadeUp: null,
    fadeDown: null,
    fadeToNext: false,
    note: "",
    trigger: null,
    osc: "",
    command: "",
    ...extra,
  }));
  return { ...base, cues };
}

const SHOWN = [
  { id: "number", shown: true },
  { id: "fade", shown: true },
  { id: "note", shown: true },
  { id: "trigger", shown: true },
] as const;

// a is a TC cue, b follows it by one second (frame 60 at 30 fps), c is a TC cue.
async function show(
  rows: Row[] = [
    ["a", 30],
    ["b", 60, { trigger: { kind: "withPrevious", delaySeconds: 1 } }],
    ["c", 120],
  ],
) {
  const transport = createMockTransport(() => 0);
  const app = await openApp(project(rows), new MemoryBackend(), transport);
  await waitFor(() => expect(transport.getState().sampleRate).toBe(48000));
  await act(() => updateSection("cues", { columns: SHOWN.map((column) => ({ ...column })) }));
  return { ...app, grid: screen.getByRole("grid", { name: "Cues" }) };
}

const cell = (grid: HTMLElement, id: string, name: string) =>
  grid.querySelector<HTMLElement>(`[data-cue-id="${id}"] [data-cell="${name}"]`) as HTMLElement;
const cueOf = (id: string) => useDocument.getState().document.cues.find((cue) => cue.id === id);
const editing = () => useCueSession.getState().editing;

test("the TRIGGER and TRIGDELAY columns show the trigger and its delay", async () => {
  const { grid } = await show();
  const headers = within(grid)
    .getAllByRole("columnheader")
    .map((header) => header.textContent);
  expect(headers).toEqual([
    "TIME",
    "CUE",
    "CUE TYPE",
    "LABEL",
    "FADE",
    "NOTE",
    "TRIGGER",
    "TRIGDELAY",
  ]);
  expect(cell(grid, "a", "trigger").textContent).toBe("TC");
  expect(cell(grid, "a", "trigDelay").textContent).toBe("");
  expect(cell(grid, "b", "trigger").textContent).toBe("F/O With");
  expect(cell(grid, "b", "trigDelay").textContent).toBe("1");
});

test("trigger cell offers TC, F/O With and F/O After", async () => {
  const { grid } = await show();
  fireEvent.doubleClick(cell(grid, "c", "trigger"));
  const select = within(cell(grid, "c", "trigger")).getByRole("combobox") as HTMLSelectElement;
  expect([...select.options].map((option) => option.textContent)).toEqual([
    "TC",
    "F/O With",
    "F/O After",
  ]);
  fireEvent.change(select, { target: { value: "afterPrevious" } });
  fireEvent.keyDown(select, { key: "Enter" });
  expect(cueOf("c")?.trigger?.kind).toBe("afterPrevious");
  expect(editing()).toBeNull();
  // Back to TC: the cue stays where it is.
  const frame = cueOf("c")?.frame;
  fireEvent.doubleClick(cell(grid, "c", "trigger"));
  const again = within(cell(grid, "c", "trigger")).getByRole("combobox");
  fireEvent.change(again, { target: { value: "tc" } });
  fireEvent.keyDown(again, { key: "Enter" });
  expect(cueOf("c")?.trigger).toBeNull();
  expect(cueOf("c")?.frame).toBe(frame);
});

test("arrow keys change the trigger option and stay in the cell", async () => {
  const { grid } = await show();
  fireEvent.doubleClick(cell(grid, "c", "trigger"));
  const select = within(cell(grid, "c", "trigger")).getByRole("combobox");
  for (const key of ["ArrowDown", "ArrowUp"]) {
    // Not prevented: the browser moves through the options.
    expect(fireEvent.keyDown(select, { key })).toBe(true);
    expect(editing()).toEqual({ cueId: "c", cell: "trigger" });
  }
  fireEvent.change(select, { target: { value: "withPrevious" } });
  fireEvent.keyDown(select, { key: "Enter" });
  expect(cueOf("c")?.trigger?.kind).toBe("withPrevious");
});

test("the first cue of a type offers only TC", async () => {
  const { grid } = await show();
  fireEvent.doubleClick(cell(grid, "a", "trigger"));
  const select = within(cell(grid, "a", "trigger")).getByRole("combobox") as HTMLSelectElement;
  expect([...select.options].map((option) => option.textContent)).toEqual(["TC"]);
});

test("trigdelay accepts seconds", async () => {
  const { grid } = await show();
  const type = (text: string) => {
    fireEvent.doubleClick(cell(grid, "b", "trigDelay"));
    const input = within(cell(grid, "b", "trigDelay")).getByRole("textbox");
    fireEvent.change(input, { target: { value: text } });
    fireEvent.keyDown(input, { key: "Enter" });
  };
  type("1.5");
  expect(cueOf("b")?.trigger?.delaySeconds).toBe(1.5);
  expect(editing()).toBeNull();
  for (const bad of ["-1", "3601", "abc"]) {
    type(bad);
    expect(within(cell(grid, "b", "trigDelay")).getByRole("alert")).toBeTruthy();
    expect(cueOf("b")?.trigger?.delaySeconds).toBe(1.5);
    fireEvent.keyDown(within(cell(grid, "b", "trigDelay")).getByRole("textbox"), { key: "Escape" });
  }
  type("");
  expect(cueOf("b")?.trigger?.delaySeconds).toBe(0);
});

test.each(["Tab", "Enter", "blur"])(
  "leaving trigdelay by %s without typing keeps the cue",
  async (how) => {
    // 13/30 s, as switching to F/O sets it, shows rounded to 0.4.
    const { grid } = await show([
      ["a", 30],
      ["b", 43, { trigger: { kind: "withPrevious", delaySeconds: 13 / 30 } }],
    ]);
    const before = cueOf("b");
    fireEvent.doubleClick(cell(grid, "b", "trigDelay"));
    const input = within(cell(grid, "b", "trigDelay")).getByRole("textbox");
    if (how === "blur") {
      vi.spyOn(document, "hasFocus").mockReturnValue(true);
      fireEvent.blur(input);
      vi.restoreAllMocks();
    } else {
      fireEvent.keyDown(input, { key: how });
    }
    expect(cueOf("b")).toEqual(before);
    const { canUndo, dirty } = useDocument.getState();
    expect({ canUndo, dirty }).toEqual({ canUndo: false, dirty: false });
  },
);

test("trigdelay is blank and skipped for TC cues", async () => {
  const { grid } = await show();
  expect(cell(grid, "c", "trigDelay").textContent).toBe("");
  fireEvent.doubleClick(cell(grid, "c", "trigDelay"));
  expect(editing()).toBeNull();
  // Tab from the TRIGGER cell of a TC cue goes on to the next row, past TRIGDELAY.
  fireEvent.doubleClick(cell(grid, "a", "trigger"));
  fireEvent.keyDown(within(cell(grid, "a", "trigger")).getByRole("combobox"), { key: "Tab" });
  expect(editing()).toEqual({ cueId: "b", cell: "number" });
  // For a follower, Tab reaches its TRIGDELAY.
  fireEvent.keyDown(within(cell(grid, "b", "number")).getByRole("textbox"), { key: "Escape" });
  fireEvent.doubleClick(cell(grid, "b", "trigger"));
  fireEvent.keyDown(within(cell(grid, "b", "trigger")).getByRole("combobox"), { key: "Tab" });
  expect(editing()).toEqual({ cueId: "b", cell: "trigDelay" });
});

test("show mode blocks both cells", async () => {
  const { grid } = await show();
  await act(() => setShowMode(true));
  fireEvent.doubleClick(cell(grid, "b", "trigger"));
  expect(editing()).toBeNull();
  fireEvent.doubleClick(cell(grid, "b", "trigDelay"));
  expect(editing()).toBeNull();
});
