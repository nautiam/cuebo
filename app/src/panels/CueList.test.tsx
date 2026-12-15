import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { MemoryBackend } from "../backend/memory";
import type { Cue, ProjectDocument } from "../backend/port";
import { useCueSession } from "../cues/session";
import { useDocument } from "../document/store";
import { updateSection, useSettings } from "../settings/store";
import { openApp, sampleProject } from "../test/app";
import { createMockTransport } from "../transport/mock";

class FakeResizeObserver {
  observe() {}
  unobserve() {}
  disconnect() {}
}

const scrolled = vi.fn();

beforeEach(() => {
  vi.stubGlobal("ResizeObserver", FakeResizeObserver);
  scrolled.mockClear();
  Element.prototype.scrollIntoView = function (this: Element) {
    scrolled(this);
  };
});

type Row = [id: string, frame: number, type?: number, extra?: Partial<Cue>];

function project(rows: Row[], offsetFrames = 0): ProjectDocument {
  const base = sampleProject(["/music/song.wav"]);
  const tracks = base.tracks.map((track) => ({ ...track, offsetFrames }));
  const cues: Cue[] = rows.map(([id, frame, type = 0, extra = {}]) => ({
    id,
    trackId: tracks[0]?.id ?? "",
    frame,
    typeId: base.cueTypes[type]?.id ?? "",
    label: "",
    number: null,
    fadeUp: null,
    fadeDown: null,
    fadeToNext: false,
    note: "",
    ...extra,
  }));
  return { ...base, tracks, cues };
}

let now = 0;

async function showList(rows: Row[], offsetFrames = 0) {
  now = 0;
  const transport = createMockTransport(() => now);
  const app = await openApp(project(rows, offsetFrames), new MemoryBackend(), transport);
  await waitFor(() => expect(transport.getState().trackId).not.toBeNull());
  await waitFor(() => expect(transport.getState().sampleRate).toBe(48000));
  return { ...app, transport, grid: screen.getByRole("grid", { name: "Cues" }) };
}

const rowsOf = (grid: HTMLElement) => within(grid).getAllByRole("row").slice(1);
const rowOf = (grid: HTMLElement, id: string) =>
  grid.querySelector<HTMLElement>(`[data-cue-id="${id}"]`) as HTMLElement;
const cell = (grid: HTMLElement, id: string, name: string) =>
  rowOf(grid, id).querySelector<HTMLElement>(`[data-cell="${name}"]`) as HTMLElement;
const cueOf = (id: string) => useDocument.getState().document.cues.find((cue) => cue.id === id);
const selected = () => useDocument.getState().selectedCueIds;

test("lists the selected track's cues in time order with offset timecode", async () => {
  const { grid } = await showList(
    [
      ["late", 90],
      ["early", 60, 1, { label: "Intro" }],
    ],
    108000,
  );
  expect(rowsOf(grid).map((row) => row.dataset.cueId)).toEqual(["early", "late"]);
  expect(cell(grid, "early", "time").textContent).toBe("01:00:02:00");
  expect(cell(grid, "early", "label").textContent).toBe("Intro");
  const headers = within(grid)
    .getAllByRole("columnheader")
    .map((header) => header.textContent);
  expect(headers).toEqual(["TIME", "CUE", "CUE TYPE", "LABEL", "FADE", "NOTE"]);
});

test("the type cell carries the type's colour and name", async () => {
  const { grid } = await showList([["a", 30, 3]]);
  const type = cell(grid, "a", "type");
  expect(type.textContent).toBe("Pyro");
  expect(type.style.getPropertyValue("--type")).toBe("#F2736B");
});

test("optional columns follow the settings, in the settings' order", async () => {
  const { grid } = await showList([["a", 30, 0, { number: "4", fadeUp: 2, note: "hi" }]]);
  await act(() =>
    updateSection("cues", {
      columns: [
        { id: "note", shown: true },
        { id: "fade", shown: true },
        { id: "number", shown: false },
      ],
    }),
  );
  const headers = within(grid)
    .getAllByRole("columnheader")
    .map((header) => header.textContent);
  expect(headers).toEqual(["TIME", "CUE TYPE", "LABEL", "NOTE", "FADE"]);
  expect(cell(grid, "a", "fade").textContent).toBe("2");
  expect(cell(grid, "a", "number")).toBeNull();
});

test("the row at or before the playhead is marked current", async () => {
  const { grid, transport } = await showList([
    ["a", 30],
    ["b", 60],
  ]);
  expect(rowOf(grid, "a").getAttribute("aria-current")).toBeNull();
  act(() => transport.seek(60 * 1600));
  expect(rowOf(grid, "b").getAttribute("aria-current")).toBe("true");
  act(() => transport.seek(59 * 1600));
  expect(rowOf(grid, "a").getAttribute("aria-current")).toBe("true");
  expect(rowOf(grid, "b").getAttribute("aria-current")).toBeNull();
});

test("the current row is scrolled into view while playing, unless auto-scroll is off", async () => {
  const { grid, transport } = await showList([
    ["a", 30],
    ["b", 60],
  ]);
  act(() => transport.play());
  now = 1100;
  act(() => transport.tick());
  expect(scrolled).toHaveBeenLastCalledWith(rowOf(grid, "a"));
  await act(() => updateSection("cues", { autoScroll: false }));
  scrolled.mockClear();
  now = 2100;
  act(() => transport.tick());
  expect(rowOf(grid, "b").getAttribute("aria-current")).toBe("true");
  expect(scrolled).not.toHaveBeenCalled();
});

test("clicking a time moves the playhead to that cue", async () => {
  const { grid, transport, user } = await showList([["a", 45]]);
  await user.click(within(cell(grid, "a", "time")).getByRole("button"));
  expect(transport.getState().positionSamples).toBe(45 * 1600);
});

test("click selects a row; Mod-click toggles; Shift-click takes the range", async () => {
  const { grid } = await showList([
    ["a", 30],
    ["b", 60],
    ["c", 90],
  ]);
  fireEvent.click(cell(grid, "b", "label"));
  expect(selected()).toEqual(["b"]);
  fireEvent.click(cell(grid, "c", "label"), { ctrlKey: true });
  expect(selected()).toEqual(["b", "c"]);
  fireEvent.click(cell(grid, "b", "label"), { ctrlKey: true });
  expect(selected()).toEqual(["c"]);
  fireEvent.click(cell(grid, "a", "type"), { shiftKey: true });
  expect(selected()).toEqual(["a", "b", "c"]);
  expect(rowOf(grid, "b").getAttribute("aria-selected")).toBe("true");
});

test("double-click or Enter on a cell edits it; Enter applies; Escape restores", async () => {
  const { grid, user } = await showList([["a", 30, 0, { label: "Old" }]]);
  await user.dblClick(cell(grid, "a", "label"));
  const input = within(grid).getByRole("textbox", { name: "LABEL" });
  expect(document.activeElement).toBe(input);
  await user.clear(input);
  await user.type(input, "Mở màn{Enter}");
  expect(cueOf("a")?.label).toBe("Mở màn");
  expect(within(grid).queryByRole("textbox")).toBeNull();

  cell(grid, "a", "note").focus();
  await user.keyboard("{Enter}");
  await user.type(within(grid).getByRole("textbox", { name: "NOTE" }), "temp{Escape}");
  expect(within(grid).queryByRole("textbox")).toBeNull();
  expect(cueOf("a")?.note).toBe("");
});

test("Tab applies and moves to the next cell; Up and Down move by row", async () => {
  const { grid, user } = await showList([
    ["a", 30],
    ["b", 60],
  ]);
  await user.dblClick(cell(grid, "a", "label"));
  await user.keyboard("Go{Tab}");
  expect(cueOf("a")?.label).toBe("Go");
  const fade = within(grid).getByRole("textbox", { name: "FADE" });
  expect(rowOf(grid, "a").contains(fade)).toBe(true);
  await user.keyboard("2{ArrowDown}");
  expect(cueOf("a")?.fadeUp).toBe(2);
  expect(rowOf(grid, "b").contains(within(grid).getByRole("textbox", { name: "FADE" }))).toBe(true);
  await user.keyboard("{ArrowUp}");
  expect(rowOf(grid, "a").contains(within(grid).getByRole("textbox", { name: "FADE" }))).toBe(true);
  await user.keyboard("{Shift>}{Tab}{/Shift}");
  expect(within(grid).getByRole("textbox", { name: "LABEL" })).toBeTruthy();
});

test("keys that confirm an input method's pre-edit text leave the cell alone", async () => {
  const { grid, user } = await showList([
    ["a", 30],
    ["b", 60],
  ]);
  await user.dblClick(cell(grid, "a", "label"));
  const input = within(grid).getByRole("textbox", { name: "LABEL" });
  fireEvent.keyDown(input, { key: "Enter", isComposing: true });
  fireEvent.keyDown(input, { key: "ArrowDown", isComposing: true });
  expect(rowOf(grid, "a").contains(within(grid).getByRole("textbox", { name: "LABEL" }))).toBe(
    true,
  );
});

test("losing the whole window's focus leaves the open cell alone", async () => {
  const { grid, user } = await showList([["a", 30]]);
  await user.dblClick(cell(grid, "a", "label"));
  const input = within(grid).getByRole("textbox", { name: "LABEL" });
  await user.type(input, "typed");
  const hasFocus = vi.spyOn(document, "hasFocus").mockReturnValue(false);
  try {
    fireEvent.blur(input);
    expect(within(grid).getByRole("textbox", { name: "LABEL" })).toBeTruthy();
    expect(useCueSession.getState().editing).not.toBeNull();
    expect(cueOf("a")?.label).toBe("");
  } finally {
    hasFocus.mockRestore();
  }
});

test("Tab past the last cell closes the edit and focuses the cell that was edited", async () => {
  const { grid, user } = await showList([["a", 30]]);
  await user.dblClick(cell(grid, "a", "note"));
  await user.keyboard("{Tab}");
  expect(within(grid).queryByRole("textbox")).toBeNull();
  expect(document.activeElement).toBe(cell(grid, "a", "note"));
});

test("a locked cue's cell does not open", async () => {
  const { grid, user } = await showList([["a", 30]]);
  act(() => {
    const store = useDocument.getState();
    store.setCueTypeLocked(store.document.cueTypes[0]?.id ?? "", true);
  });
  await user.dblClick(cell(grid, "a", "label"));
  expect(within(grid).queryByRole("textbox")).toBeNull();
});

test("a refused value keeps the cell open and says why", async () => {
  const { grid, user } = await showList([["a", 30]]);
  await user.dblClick(cell(grid, "a", "fade"));
  await user.keyboard("soon{Enter}");
  expect(within(grid).getByRole("textbox", { name: "FADE" })).toBeTruthy();
  expect(within(grid).getByRole("alert").textContent).toBe("Write a fade like 2, 1/2 or +.");
  await user.keyboard("{Escape}");
  expect(within(grid).queryByRole("alert")).toBeNull();
  expect(cueOf("a")?.fadeUp).toBeNull();
});

test("dragging a column edge resizes it and the width is saved", async () => {
  const backend = new MemoryBackend();
  const save = vi.spyOn(backend, "saveSettings");
  now = 0;
  await openApp(
    project([["a", 30]]),
    backend,
    createMockTransport(() => now),
  );
  const grid = screen.getByRole("grid", { name: "Cues" });
  const edge = within(grid).getByRole("separator", { name: "Resize NOTE" });
  const before = useSettings.getState().settings.cues.columnWidths.note;
  expect(before).toBeUndefined();
  save.mockClear();
  fireEvent.pointerDown(edge, { button: 0, clientX: 300 });
  fireEvent.pointerMove(window, { clientX: 340 });
  expect(useSettings.getState().settings.cues.columnWidths.note).toBeUndefined();
  expect(save).not.toHaveBeenCalled();
  fireEvent.pointerUp(window, { clientX: 340 });
  await waitFor(() => expect(save).toHaveBeenCalledTimes(1));
  expect(useSettings.getState().settings.cues.columnWidths.note).toBe(56 + 40);
});

test("a resize the system cancels saves nothing", async () => {
  const backend = new MemoryBackend();
  const save = vi.spyOn(backend, "saveSettings");
  await openApp(
    project([["a", 30]]),
    backend,
    createMockTransport(() => 0),
  );
  const grid = screen.getByRole("grid", { name: "Cues" });
  save.mockClear();
  fireEvent.pointerDown(within(grid).getByRole("separator", { name: "Resize NOTE" }), {
    button: 0,
    clientX: 300,
  });
  fireEvent.pointerMove(window, { clientX: 340 });
  fireEvent.pointerCancel(window, { clientX: 340 });
  expect(useSettings.getState().settings.cues.columnWidths.note).toBeUndefined();
  expect(save).not.toHaveBeenCalled();
});

test("the list is empty with a hint when the track has no cues", async () => {
  const { grid } = await showList([]);
  expect(rowsOf(grid)).toHaveLength(0);
  expect(
    screen.getByText("No cues on this track. Click a cue type or press 1 to 0 to drop one."),
  ).toBeTruthy();
});

test("drawing the list does not search the selection once for every row", async () => {
  const rows: Row[] = Array.from({ length: 600 }, (_, i) => [`c${i}`, i * 2]);
  const { grid, transport } = await showList(rows);
  act(() => useDocument.getState().selectCues(rows.map(([id]) => id)));
  const selection = useDocument.getState().selectedCueIds;
  expect(selection).toHaveLength(600);
  const original = Array.prototype.includes;
  let searches = 0;
  Array.prototype.includes = function (this: unknown[], ...args: [unknown, number?]) {
    if (this === selection) searches += 1;
    return original.apply(this, args);
  } as typeof Array.prototype.includes;
  try {
    // A new current row draws the list again with the same selection.
    act(() => transport.seek(5 * 1600));
    await waitFor(() => expect(rowOf(grid, "c2").getAttribute("aria-current")).toBe("true"));
  } finally {
    Array.prototype.includes = original;
  }
  expect(rowOf(grid, "c599").getAttribute("aria-selected")).toBe("true");
  expect(searches).toBeLessThan(10);
}, 20000);
