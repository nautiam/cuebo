import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { MemoryBackend } from "../backend/memory";
import type { Cue, ProjectDocument } from "../backend/port";
import { beginEdit, useCueSession } from "../cues/session";
import { useDocument } from "../document/store";
import { updateSection, useSettings } from "../settings/store";
import { openApp, sampleProject } from "../test/app";
import { createMockTransport } from "../transport/mock";

vi.mock("../timecode/timecode", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../timecode/timecode")>();
  return { ...actual, formatTimecode: vi.fn(actual.formatTimecode) };
});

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
    trigger: null,
    osc: "",
    command: "",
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
  expect(type.title).toBe("Pyro");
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

test("a text cell shows its full text on hover", async () => {
  const note = "Bump the strobes on the downbeat, then fade the wash over the bridge";
  const label = "Second chorus big look with every mover";
  const { grid } = await showList([
    ["a", 30, 0, { note, label }],
    ["b", 60],
  ]);
  expect(cell(grid, "a", "note").title).toBe(note);
  expect(cell(grid, "a", "label").title).toBe(label);
  expect(cell(grid, "b", "note").hasAttribute("title")).toBe(false);
});

// Widths measured in the app's fonts: the headers, the longest default type names and GHI CHÚ.
test("the default columns fit their headers and type names, and the side panel", async () => {
  const { grid } = await showList([["a", 30]]);
  const template = grid.style.getPropertyValue("--cue-columns");
  expect(template).toBe("90px 36px 72px minmax(48px, 1fr) 40px 56px");
  const widths = [...template.matchAll(/(\d+)px/g)].map((match) => Number(match[1]));
  // The side column is 360px, less its 1px border and a 17px scrollbar, as on Windows.
  expect(widths.reduce((sum, width) => sum + width, 0)).toBeLessThanOrEqual(342);
  // The widths count on 4px of padding each side.
  const css = readFileSync(resolve(process.cwd(), "src/panels/cueList.css"), "utf8");
  for (const rule of [".cue-list-header {", ".cue-list-cell {"]) {
    const body = css.slice(css.indexOf(rule), css.indexOf("}", css.indexOf(rule)));
    expect(body, rule).toMatch(/padding: (\S+ )?var\(--space-1\);/);
  }
});

test("the TRIGDELAY header fits its column", async () => {
  const { grid } = await showList([["a", 30]]);
  await act(() => updateSection("cues", { columns: [{ id: "trigger", shown: true }] }));
  expect(grid.style.getPropertyValue("--cue-columns")).toBe(
    "90px 72px minmax(48px, 1fr) 72px 76px",
  );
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

// Windowed list: jsdom has no layout, so the viewport height is given by hand.
const ROW = 28;
const manyRows = (count: number): Row[] => Array.from({ length: count }, (_, i) => [`c${i}`, i]);

function viewport(height: number) {
  Object.defineProperty(HTMLElement.prototype, "clientHeight", {
    configurable: true,
    get(this: HTMLElement) {
      return this.classList.contains("cue-list") ? height : 0;
    },
  });
}

afterEach(() => {
  Reflect.deleteProperty(HTMLElement.prototype, "clientHeight");
});

const listOf = (grid: HTMLElement) => grid.closest(".cue-list") as HTMLElement;
const drawn = (grid: HTMLElement) => grid.querySelectorAll("tr.cue-list-row").length;

function scrollTo(grid: HTMLElement, top: number) {
  const list = listOf(grid);
  list.scrollTop = top;
  fireEvent.scroll(list);
}

test("5,000 cues draw only the rows in view and keep the full scroll length", async () => {
  viewport(300);
  const { grid } = await showList(manyRows(5000));
  expect(drawn(grid)).toBeLessThan(60);
  expect(rowOf(grid, "c0")).toBeTruthy();
  expect(rowOf(grid, "c4999")).toBeNull();
  expect(grid.getAttribute("aria-rowcount")).toBe("5001");
  const spacers = [...grid.querySelectorAll<HTMLElement>(".cue-list-spacer")];
  const gap = spacers.reduce((sum, spacer) => sum + Number.parseFloat(spacer.style.height), 0);
  expect(gap + drawn(grid) * ROW).toBe(5000 * ROW);
  expect(spacers.every((spacer) => spacer.getAttribute("aria-hidden") === "true")).toBe(true);
});

test("scrolling draws the rows that come into view and drops the old ones", async () => {
  viewport(300);
  const { grid } = await showList(manyRows(5000));
  scrollTo(grid, 2500 * ROW);
  await waitFor(() => expect(rowOf(grid, "c2500")).toBeTruthy());
  expect(rowOf(grid, "c2500").getAttribute("aria-rowindex")).toBe("2502");
  // c0 stays: its TIME cell is the grid's Tab stop.
  expect(rowOf(grid, "c1")).toBeNull();
  expect(drawn(grid)).toBeLessThan(60);
});

test("a cell being edited stays drawn, with its text, when the list is scrolled far away", async () => {
  viewport(300);
  const { grid, user, services } = await showList(manyRows(5000));
  act(() => {
    beginEdit("c0", "label", services);
  });
  const input = await within(grid).findByRole("textbox", { name: "LABEL" });
  await user.type(input, "typed");
  scrollTo(grid, 3000 * ROW);
  await waitFor(() => expect(rowOf(grid, "c3000")).toBeTruthy());
  const still = within(grid).getByRole("textbox", { name: "LABEL" }) as HTMLInputElement;
  expect(still.value).toBe("typed");
  expect(still).toBe(input);
});

test("editing a cue that is out of view draws its row and focuses the input", async () => {
  viewport(300);
  const { grid, services } = await showList(manyRows(5000));
  expect(rowOf(grid, "c4000")).toBeNull();
  act(() => {
    beginEdit("c4000", "label", services);
  });
  const input = await within(grid).findByRole("textbox", { name: "LABEL" });
  expect(rowOf(grid, "c4000").contains(input)).toBe(true);
  expect(document.activeElement).toBe(input);
});

test("while playing, a current row that is not drawn is scrolled into view", async () => {
  viewport(300);
  const { grid, transport } = await showList(manyRows(5000));
  const list = listOf(grid);
  expect(list.scrollTop).toBe(0);
  // The Tab stop stays on c0, so the row coming up is not drawn.
  cell(grid, "c0", "label").focus();
  act(() => transport.play());
  act(() => transport.seek(1500 * 1600));
  now = 10;
  act(() => transport.tick());
  expect(list.scrollTop).toBeGreaterThanOrEqual(1500 * ROW - 300);
  expect(list.scrollTop).toBeLessThanOrEqual(1501 * ROW + ROW);
});

test("choosing one cue does not draw every row again", async () => {
  const { grid, user } = await showList(manyRows(400));
  const format = vi.mocked((await import("../timecode/timecode")).formatTimecode);
  expect(drawn(grid)).toBe(400);
  format.mockClear();
  await user.click(cell(grid, "c5", "type"));
  expect(selected()).toEqual(["c5"]);
  expect(format.mock.calls.length).toBeLessThan(10);
});

test("a list that gets shorter while scrolled far down draws its first rows again", async () => {
  viewport(300);
  const { grid } = await showList(manyRows(5000));
  scrollTo(grid, 2500 * ROW);
  await waitFor(() => expect(rowOf(grid, "c2500")).toBeTruthy());
  // The browser clamps the position of a shorter list without a scroll event.
  listOf(grid).scrollTop = 0;
  act(() => {
    const { document } = useDocument.getState();
    useDocument.setState({ document: { ...document, cues: document.cues.slice(0, 30) } });
  });
  await waitFor(() => expect(rowOf(grid, "c0")).toBeTruthy());
  expect(rowOf(grid, "c20")).toBeTruthy();
});

// jsdom lays nothing out, so the header measures 0 and the list falls back to one row: 28 px.
const HEAD = ROW;

test("opening a cell near the top while scrolled far down scrolls up to it", async () => {
  viewport(300);
  const { grid, services } = await showList(manyRows(5000));
  scrollTo(grid, 4900 * ROW);
  await waitFor(() => expect(rowOf(grid, "c4900")).toBeTruthy());
  act(() => {
    beginEdit("c3", "label", services);
  });
  await within(grid).findByRole("textbox", { name: "LABEL" });
  expect(listOf(grid).scrollTop).toBe(3 * ROW);
});

test("opening a cell far below scrolls down until its row meets the bottom edge", async () => {
  viewport(300);
  const { grid, services } = await showList(manyRows(5000));
  act(() => {
    beginEdit("c100", "label", services);
  });
  await within(grid).findByRole("textbox", { name: "LABEL" });
  // 28 + 101 x 28 - 300 = 2556.
  expect(listOf(grid).scrollTop).toBe(HEAD + 101 * ROW - 300);
});

test("opening a cell that is fully in view does not scroll", async () => {
  viewport(300);
  const { grid, services } = await showList(manyRows(5000));
  act(() => {
    beginEdit("c3", "label", services);
  });
  await within(grid).findByRole("textbox", { name: "LABEL" });
  expect(listOf(grid).scrollTop).toBe(0);
});

test("scrolling away from an open cell is not pulled back", async () => {
  viewport(300);
  const { grid, services } = await showList(manyRows(5000));
  act(() => {
    beginEdit("c3", "label", services);
  });
  await within(grid).findByRole("textbox", { name: "LABEL" });
  scrollTo(grid, 3000 * ROW);
  await waitFor(() => expect(rowOf(grid, "c3000")).toBeTruthy());
  expect(listOf(grid).scrollTop).toBe(3000 * ROW);
  expect(within(grid).getByRole("textbox", { name: "LABEL" })).toBeTruthy();
});

test("moving down into a row past the bottom edge scrolls the list with it", async () => {
  viewport(300);
  const { grid, user, services } = await showList(manyRows(5000));
  act(() => {
    beginEdit("c8", "label", services);
  });
  await within(grid).findByRole("textbox", { name: "LABEL" });
  expect(listOf(grid).scrollTop).toBe(0);
  await user.keyboard("{ArrowDown}");
  await waitFor(() => expect(rowOf(grid, "c9").querySelector("input")).toBeTruthy());
  // Row 9 ends at 28 + 10 x 28 = 308, 8 px past the bottom.
  expect(listOf(grid).scrollTop).toBe(HEAD + 10 * ROW - 300);
});

test("Tab reaches the grid once, at the TIME cell of the current cue", async () => {
  const { grid, user, transport } = await showList([
    ["a", 0],
    ["b", 30],
    ["c", 60],
  ]);
  act(() => transport.seek(35 * 1600));
  await waitFor(() => expect(rowOf(grid, "b").getAttribute("aria-current")).toBe("true"));
  const stops = [...grid.querySelectorAll<HTMLElement>("[tabindex]")].filter(
    (each) => each.tabIndex === 0,
  );
  expect(stops).toEqual([cell(grid, "b", "time")]);
  screen.getByRole("separator", { name: "Resize the cue list" }).focus();
  await user.tab();
  expect(document.activeElement).toBe(cell(grid, "b", "time"));
});

test("the arrows walk the cells, TIME and CUE TYPE too; Home and End go to the row's ends", async () => {
  const { grid, user } = await showList([
    ["a", 0],
    ["b", 30],
  ]);
  cell(grid, "a", "time").focus();
  await user.keyboard("{ArrowRight}");
  expect(document.activeElement).toBe(cell(grid, "a", "number"));
  await user.keyboard("{ArrowRight}");
  expect(document.activeElement).toBe(cell(grid, "a", "type"));
  await user.keyboard("{End}");
  expect(document.activeElement).toBe(cell(grid, "a", "note"));
  await user.keyboard("{ArrowDown}");
  expect(document.activeElement).toBe(cell(grid, "b", "note"));
  expect(selected()).toEqual(["b"]);
  await user.keyboard("{Home}");
  expect(document.activeElement).toBe(cell(grid, "b", "time"));
  await user.keyboard("{ArrowLeft}{ArrowUp}");
  expect(document.activeElement).toBe(cell(grid, "a", "time"));
  expect(selected()).toEqual(["a"]);
  // The cell walked to is the grid's one Tab stop.
  expect(cell(grid, "a", "time").tabIndex).toBe(0);
  expect(cell(grid, "b", "time").tabIndex).toBe(-1);
});

test("TIME is edited from the keyboard: Enter or F2 opens it, Enter applies, Escape goes back", async () => {
  const { grid, user } = await showList([["a", 30]]);
  cell(grid, "a", "time").focus();
  await user.keyboard("{Enter}");
  const input = within(grid).getByRole("textbox", { name: "TIME" });
  expect(document.activeElement).toBe(input);
  await user.clear(input);
  await user.type(input, "00:00:02:00{Enter}");
  expect(cueOf("a")?.frame).toBe(60);
  expect(document.activeElement).toBe(cell(grid, "a", "time"));
  await user.keyboard("{F2}");
  expect(document.activeElement).toBe(within(grid).getByRole("textbox", { name: "TIME" }));
  await user.keyboard("{Escape}");
  expect(within(grid).queryByRole("textbox")).toBeNull();
  expect(document.activeElement).toBe(cell(grid, "a", "time"));
});

test("in the grid the arrows move between cells and never nudge the playhead", async () => {
  const { grid, user, transport } = await showList([["a", 0]]);
  act(() => transport.seek(48000));
  cell(grid, "a", "note").focus();
  await user.keyboard("{ArrowRight}{ArrowRight}");
  expect(transport.getState().positionSamples).toBe(48000);
  expect(document.activeElement).toBe(cell(grid, "a", "note"));
  cell(grid, "a", "time").focus();
  await user.keyboard("{ArrowLeft}{ArrowUp}{ArrowDown}");
  expect(transport.getState().positionSamples).toBe(48000);
});

test("from a cell, Shift or Alt with an arrow still nudges the playhead or the cue", async () => {
  const { grid, user, transport } = await showList([["a", 30]]);
  act(() => transport.seek(48000));
  cell(grid, "a", "label").focus();
  await user.keyboard("{Shift>}{ArrowRight}{/Shift}");
  expect(transport.getState().positionSamples).toBeGreaterThan(48000);
  act(() => useDocument.getState().selectCues(["a"], "a"));
  const frame = cueOf("a")?.frame ?? 0;
  cell(grid, "a", "label").focus();
  await user.keyboard("{Alt>}{ArrowRight}{/Alt}");
  expect(cueOf("a")?.frame).toBeGreaterThan(frame);
});

test("from a cell, Space still plays and a number key still drops a cue", async () => {
  const { grid, user, transport } = await showList([["a", 0]]);
  cell(grid, "a", "label").focus();
  await user.keyboard(" ");
  expect(transport.getState().status).toBe("playing");
  await user.keyboard(" ");
  const before = useDocument.getState().document.cues.length;
  await user.keyboard("2");
  expect(useDocument.getState().document.cues.length).toBe(before + 1);
});

const details = () => screen.queryByRole("group", { name: "Cue details" });

test("one selected cue shows its label and note below the list; none or several show nothing", async () => {
  await showList([
    ["a", 30, 0, { label: "Intro", note: "line 1\nline 2" }],
    ["b", 60],
  ]);
  expect(details()).toBeNull();
  act(() => useDocument.getState().selectCues(["a"], "a"));
  const box = details() as HTMLElement;
  expect(within(box).getByRole<HTMLInputElement>("textbox", { name: "LABEL" }).value).toBe("Intro");
  const note = within(box).getByRole<HTMLTextAreaElement>("textbox", { name: "NOTE" });
  expect(note.tagName).toBe("TEXTAREA");
  expect(note.value).toBe("line 1\nline 2");
  act(() => useDocument.getState().selectCues(["a", "b"], "a"));
  expect(details()).toBeNull();
});

test("the note box keeps line breaks; leaving it applies one undo step, Escape restores", async () => {
  const { user } = await showList([["a", 30, 0, { label: "Old" }]]);
  act(() => useDocument.getState().selectCues(["a"], "a"));
  const note = within(details() as HTMLElement).getByRole("textbox", { name: "NOTE" });
  await user.click(note);
  await user.keyboard("first{Enter}second");
  expect(cueOf("a")?.note).toBe("");
  await user.keyboard("{Control>}{Enter}{/Control}");
  expect(cueOf("a")?.note).toBe("first\nsecond");
  act(() => useDocument.getState().undo());
  expect(cueOf("a")?.note).toBe("");

  const label = within(details() as HTMLElement).getByRole("textbox", { name: "LABEL" });
  await user.click(label);
  await user.keyboard("{Control>}a{/Control}Temp{Escape}");
  expect(cueOf("a")?.label).toBe("Old");
  expect(
    (within(details() as HTMLElement).getByRole("textbox", { name: "LABEL" }) as HTMLInputElement)
      .value,
  ).toBe("Old");
  await user.click(within(details() as HTMLElement).getByRole("textbox", { name: "LABEL" }));
  await user.keyboard("{Control>}a{/Control}New");
  await user.click(document.body);
  expect(cueOf("a")?.label).toBe("New");
});

test("typing in the box does not play or drop cues", async () => {
  const { user, transport } = await showList([["a", 30]]);
  act(() => useDocument.getState().selectCues(["a"], "a"));
  await user.click(within(details() as HTMLElement).getByRole("textbox", { name: "NOTE" }));
  const before = useDocument.getState().document.cues.length;
  await user.keyboard(" 2");
  expect(transport.getState().status).not.toBe("playing");
  expect(useDocument.getState().document.cues.length).toBe(before);
});

test("a locked cue's box is read only", async () => {
  await showList([["a", 30]]);
  act(() => {
    const store = useDocument.getState();
    store.setCueTypeLocked(store.document.cueTypes[0]?.id ?? "", true);
    store.selectCues(["a"], "a");
  });
  const box = details() as HTMLElement;
  expect(within(box).getByRole<HTMLInputElement>("textbox", { name: "LABEL" }).readOnly).toBe(true);
  expect(within(box).getByRole<HTMLTextAreaElement>("textbox", { name: "NOTE" }).readOnly).toBe(
    true,
  );
});

test("a note with line breaks reads on one line in the table and opens in the box", async () => {
  const { grid, user } = await showList([
    ["a", 30, 0, { note: "one\ntwo" }],
    ["b", 60],
  ]);
  expect(cell(grid, "a", "note").textContent).toBe("one two");
  expect(cell(grid, "a", "note").title).toBe("one\ntwo");
  cell(grid, "a", "note").focus();
  await user.keyboard("{Enter}");
  expect(within(grid).queryByRole("textbox")).toBeNull();
  expect(selected()).toEqual(["a"]);
  expect(document.activeElement).toBe(
    within(details() as HTMLElement).getByRole("textbox", { name: "NOTE" }),
  );
  await user.keyboard("{Escape}");
  await user.dblClick(cell(grid, "a", "note"));
  expect(within(grid).queryByRole("textbox")).toBeNull();
  expect(document.activeElement?.tagName).toBe("TEXTAREA");
  // Walking the cells passes it by rather than flattening it.
  await user.dblClick(cell(grid, "b", "note"));
  await user.keyboard("{ArrowUp}");
  expect(cueOf("a")?.note).toBe("one\ntwo");
});

test("Enter on CUE TYPE lists the unlocked types; Enter applies, Escape keeps the old one", async () => {
  const { grid, user } = await showList([["a", 30, 0, { label: "Go", osc: "" }]]);
  const types = useDocument.getState().document.cueTypes;
  act(() => useDocument.getState().setCueTypeLocked(types[2]?.id ?? "", true));
  cell(grid, "a", "type").focus();
  await user.keyboard("{Enter}");
  const list = within(grid).getByRole<HTMLSelectElement>("combobox", { name: "CUE TYPE" });
  expect(document.activeElement).toBe(list);
  const names = [...list.options].map((option) => option.textContent);
  expect(names).toEqual(types.filter((_, i) => i !== 2).map((type) => type.name));
  expect(list.value).toBe(types[0]?.id);
  await user.selectOptions(list, types[1]?.id ?? "");
  await user.keyboard("{Escape}");
  expect(cueOf("a")?.typeId).toBe(types[0]?.id);
  expect(document.activeElement).toBe(cell(grid, "a", "type"));

  await user.dblClick(cell(grid, "a", "type"));
  await user.selectOptions(
    within(grid).getByRole("combobox", { name: "CUE TYPE" }),
    types[3]?.id ?? "",
  );
  await user.keyboard("{Enter}");
  expect(cueOf("a")).toMatchObject({ typeId: types[3]?.id, label: "Go", frame: 30 });
  expect(cell(grid, "a", "type").textContent).toBe(types[3]?.name);
});

test("a new type for one of several selected cues goes to all of them, as one undo step", async () => {
  const { grid, user } = await showList([
    ["a", 30],
    ["b", 60],
    ["c", 90],
  ]);
  const types = useDocument.getState().document.cueTypes;
  act(() => useDocument.getState().selectCues(["a", "c"], "a"));
  cell(grid, "c", "type").focus();
  await user.keyboard("{F2}");
  await user.selectOptions(
    within(grid).getByRole("combobox", { name: "CUE TYPE" }),
    types[1]?.id ?? "",
  );
  await user.keyboard("{Enter}");
  expect(["a", "b", "c"].map((id) => cueOf(id)?.typeId)).toEqual([
    types[1]?.id,
    types[0]?.id,
    types[1]?.id,
  ]);
  act(() => useDocument.getState().undo());
  expect(["a", "b", "c"].map((id) => cueOf(id)?.typeId)).toEqual([
    types[0]?.id,
    types[0]?.id,
    types[0]?.id,
  ]);
});

test("a locked cue's type does not open", async () => {
  const { grid, user } = await showList([["a", 30]]);
  act(() => {
    const store = useDocument.getState();
    store.setCueTypeLocked(store.document.cueTypes[0]?.id ?? "", true);
  });
  await user.dblClick(cell(grid, "a", "type"));
  expect(within(grid).queryByRole("combobox")).toBeNull();
});

const searchBox = () => screen.queryByRole("searchbox", { name: "Find cues" });

test("Ctrl+F opens a search above the list; it keeps the cues with the text, Escape clears it", async () => {
  const { grid, user } = await showList([
    ["a", 30, 0, { label: "Đạo cụ" }],
    ["b", 60, 0, { note: "khói DAO CU" }],
    ["c", 90, 0, { number: "12", label: "Pyro" }],
  ]);
  expect(searchBox()).toBeNull();
  cell(grid, "a", "label").focus();
  await user.keyboard("{Control>}f{/Control}");
  const box = searchBox() as HTMLInputElement;
  expect(document.activeElement).toBe(box);
  await user.keyboard("dao cu");
  expect(rowsOf(grid).map((row) => row.dataset.cueId)).toEqual(["a", "b"]);
  // Plain keys type in the box instead of dropping cues.
  expect(useDocument.getState().document.cues).toHaveLength(3);
  await user.clear(box);
  await user.keyboard("12");
  expect(rowsOf(grid).map((row) => row.dataset.cueId)).toEqual(["c"]);
  await user.keyboard("{Escape}");
  expect(searchBox()).toBeNull();
  expect(rowsOf(grid)).toHaveLength(3);
  expect(grid.contains(document.activeElement)).toBe(true);
});

test("a search with no match says so; an empty one closes when left", async () => {
  const { grid, user } = await showList([["a", 30, 0, { label: "Go" }]]);
  await user.keyboard("{Control>}f{/Control}");
  await user.keyboard("haze");
  expect(rowsOf(grid)).toHaveLength(0);
  expect(screen.getByText("No cue contains “haze”.")).toBeTruthy();
  await user.click(document.body);
  expect(searchBox()).not.toBeNull();
  await user.clear(searchBox() as HTMLElement);
  await user.click(document.body);
  expect(searchBox()).toBeNull();
});

test("while searching, numbering down the list numbers only the cues it shows", async () => {
  const { grid, user } = await showList([
    ["a", 30, 0, { label: "Go" }],
    ["b", 60, 0, { label: "Stop" }],
    ["c", 90, 0, { label: "Go again" }],
  ]);
  act(() => useCueSession.setState({ search: "go" }));
  await user.dblClick(cell(grid, "a", "number"));
  await user.keyboard("10+1{Enter}");
  expect(["a", "b", "c"].map((id) => cueOf(id)?.number)).toEqual(["10", null, "11"]);
  act(() => useCueSession.setState({ search: null }));
});

const boxField = (name: string) =>
  within(details() as HTMLElement).getByRole<HTMLInputElement & HTMLTextAreaElement>("textbox", {
    name,
  });

test("a search drops the cues it hides from the selection, so Delete takes only the one shown", async () => {
  const { grid, user } = await showList([
    ["a", 30, 0, { label: "Go" }],
    ["b", 60, 0, { label: "Stop" }],
    ["c", 90, 0, { label: "Hold" }],
  ]);
  cell(grid, "a", "label").focus();
  await user.keyboard("{Control>}a{/Control}");
  expect(selected()).toEqual(["a", "b", "c"]);
  act(() => useCueSession.setState({ search: "stop" }));
  expect(selected()).toEqual(["b"]);
  cell(grid, "b", "label").focus();
  await user.keyboard("{Delete}");
  expect(useDocument.getState().document.cues.map((cue) => cue.id)).toEqual(["a", "c"]);
  act(() => useCueSession.setState({ search: null }));
});

test("text typed in the box is kept when another cue gets selected without leaving the field", async () => {
  const { user } = await showList([
    ["a", 30],
    ["b", 60],
  ]);
  act(() => useDocument.getState().selectCues(["a"], "a"));
  await user.click(boxField("NOTE"));
  await user.keyboard("kept");
  act(() => useDocument.getState().selectCues(["b"], "b"));
  expect(cueOf("a")?.note).toBe("kept");
  expect(boxField("NOTE").value).toBe("");
  act(() => useDocument.getState().undo());
  expect(cueOf("a")?.note).toBe("");
});

test("focusing and leaving a note with CR LF line breaks changes nothing", async () => {
  const { user } = await showList([["a", 30, 0, { note: "one\r\ntwo" }]]);
  act(() => useDocument.getState().selectCues(["a"], "a"));
  const before = useDocument.getState().history;
  await user.click(boxField("NOTE"));
  await user.click(boxField("LABEL"));
  await user.click(document.body);
  expect(useDocument.getState().history).toBe(before);
  expect(cueOf("a")?.note).toBe("one\r\ntwo");
});

test("a drop while searching for something else clears the search and opens the label", async () => {
  const { grid, user } = await showList([["a", 30, 0, { label: "Go" }]]);
  await act(() => updateSection("cues", { labelOnCreate: true }));
  act(() => useCueSession.setState({ search: "go" }));
  (document.activeElement as HTMLElement | null)?.blur();
  await user.keyboard("2");
  expect(useCueSession.getState().search).toBeNull();
  expect(within(grid).getByRole("textbox", { name: "LABEL" })).toBeTruthy();
});

test("renaming the found cue so it no longer matches keeps its box", async () => {
  const { user } = await showList([
    ["a", 30, 0, { label: "Go" }],
    ["b", 60, 0, { label: "Stop" }],
  ]);
  act(() => useCueSession.setState({ search: "go" }));
  act(() => useDocument.getState().selectCues(["a"], "a"));
  await user.click(boxField("LABEL"));
  await user.keyboard("{Control>}a{/Control}Wash{Enter}");
  expect(cueOf("a")?.label).toBe("Wash");
  expect(selected()).toEqual(["a"]);
  expect(boxField("LABEL").value).toBe("Wash");
  act(() => useCueSession.setState({ search: null }));
});

test("the box appearing scrolls the selected row into view", async () => {
  viewport(300);
  const { grid } = await showList(manyRows(5000));
  act(() => useDocument.getState().selectCues(["c100"], "c100"));
  expect(details()).not.toBeNull();
  expect(listOf(grid).scrollTop).toBe(HEAD + 101 * ROW - 300);
});

test("with several cues selected, choosing the edited cue's own type still gives it to the others", async () => {
  const { grid, user } = await showList([
    ["a", 30, 1],
    ["b", 60, 0],
  ]);
  const types = useDocument.getState().document.cueTypes;
  act(() => useDocument.getState().selectCues(["a", "b"], "a"));
  cell(grid, "a", "type").focus();
  await user.keyboard("{Enter}{Enter}");
  expect(cueOf("b")?.typeId).toBe(types[1]?.id);
});

test("Escape, Enter or Ctrl+Enter in the box puts the keyboard back on the row's cell", async () => {
  const { grid, user } = await showList([["a", 30]]);
  act(() => useDocument.getState().selectCues(["a"], "a"));
  await user.click(boxField("NOTE"));
  await user.keyboard("x{Escape}");
  expect(document.activeElement).toBe(cell(grid, "a", "note"));
  await user.click(boxField("NOTE"));
  await user.keyboard("y{Control>}{Enter}{/Control}");
  expect(cueOf("a")?.note).toBe("y");
  expect(document.activeElement).toBe(cell(grid, "a", "note"));
  await user.click(boxField("LABEL"));
  await user.keyboard("Go{Enter}");
  expect(cueOf("a")?.label).toBe("Go");
  expect(document.activeElement).toBe(cell(grid, "a", "label"));
});

test("typing in the box pauses playback while labelling, and plays again after", async () => {
  const { user, transport } = await showList([["a", 30]]);
  await act(() => updateSection("cues", { pauseWhileLabelling: true }));
  act(() => useDocument.getState().selectCues(["a"], "a"));
  act(() => transport.play());
  await user.click(boxField("NOTE"));
  expect(transport.getState().status).toBe("paused");
  await user.keyboard("cue");
  await user.click(document.body);
  expect(cueOf("a")?.note).toBe("cue");
  expect(transport.getState().status).toBe("playing");
});

test("Tab or a click away from an untouched CUE TYPE list changes no cue, even with several selected", async () => {
  const { grid, user } = await showList([
    ["a", 30, 1],
    ["b", 60, 0],
  ]);
  const types = useDocument.getState().document.cueTypes;
  act(() => useDocument.getState().selectCues(["a", "b"], "a"));
  cell(grid, "a", "type").focus();
  await user.keyboard("{Enter}{Tab}");
  expect(cueOf("b")?.typeId).toBe(types[0]?.id);
  cell(grid, "a", "type").focus();
  await user.keyboard("{Enter}");
  expect(within(grid).getByRole("combobox", { name: "CUE TYPE" })).toBeTruthy();
  await user.click(document.body);
  expect(cueOf("b")?.typeId).toBe(types[0]?.id);
});

test("Tab from LABEL to NOTE in the box keeps playback paused", async () => {
  const { user, transport } = await showList([["a", 30]]);
  await act(() => updateSection("cues", { pauseWhileLabelling: true }));
  act(() => useDocument.getState().selectCues(["a"], "a"));
  act(() => transport.play());
  await user.click(boxField("LABEL"));
  await user.keyboard("Go");
  const play = vi.spyOn(transport, "play");
  const label = boxField("LABEL");
  const note = boxField("NOTE");
  // The browser blurs, React draws the new label, then the note takes focus.
  const active = vi.spyOn(document, "activeElement", "get").mockReturnValue(document.body);
  await act(async () => {
    fireEvent.blur(label, { relatedTarget: note });
  });
  active.mockRestore();
  act(() => note.focus());
  expect(cueOf("a")?.label).toBe("Go");
  expect(play).not.toHaveBeenCalled();
  expect(transport.getState().status).toBe("paused");
});

test("a double-click whose second click lands on another row, after the list moved, opens the first", async () => {
  const { grid } = await showList([
    ["a", 30],
    ["b", 60],
  ]);
  fireEvent.click(cell(grid, "a", "label"), { detail: 1 });
  fireEvent.click(cell(grid, "b", "label"), { detail: 2 });
  fireEvent.dblClick(cell(grid, "b", "label"), { detail: 2 });
  expect(selected()).toEqual(["a"]);
  expect(rowOf(grid, "a").contains(within(grid).getByRole("textbox", { name: "LABEL" }))).toBe(
    true,
  );
});

test("a double-click whose second click lands on the box it just opened opens the first row's cell", async () => {
  const { grid } = await showList([
    ["a", 30],
    ["b", 60],
  ]);
  fireEvent.click(cell(grid, "a", "fade"), { detail: 1 });
  expect(details()).not.toBeNull();
  const note = boxField("NOTE");
  expect(fireEvent.mouseDown(note, { detail: 2 })).toBe(false);
  expect(fireEvent.click(note, { detail: 2 })).toBe(false);
  fireEvent.dblClick(note, { detail: 2 });
  const input = within(grid).getByRole("textbox", { name: "FADE" });
  expect(rowOf(grid, "a").contains(input)).toBe(true);
  expect(document.activeElement).toBe(input);
  // With the box already there, a double-click in it is its own.
  fireEvent.keyDown(input, { key: "Escape" });
  fireEvent.click(cell(grid, "a", "label"), { detail: 1 });
  expect(fireEvent.mouseDown(boxField("NOTE"), { detail: 2 })).toBe(true);
});

test("a quick second Ctrl-click on the same row still turns it off", async () => {
  const { grid } = await showList([
    ["a", 30],
    ["b", 60],
  ]);
  act(() => useDocument.getState().selectCues(["b"], "b"));
  fireEvent.click(cell(grid, "a", "label"), { ctrlKey: true, detail: 1 });
  expect(selected()).toEqual(["b", "a"]);
  fireEvent.click(cell(grid, "a", "label"), { ctrlKey: true, detail: 2 });
  expect(selected()).toEqual(["b"]);
});

test("a double-click that began off the rows does not open an earlier clicked row", async () => {
  const { grid } = await showList([
    ["a", 30],
    ["b", 60],
  ]);
  fireEvent.click(cell(grid, "a", "label"), { detail: 1 });
  fireEvent.click(within(grid).getAllByRole("columnheader")[0] as HTMLElement, { detail: 1 });
  fireEvent.click(cell(grid, "b", "label"), { detail: 2 });
  fireEvent.dblClick(cell(grid, "b", "label"), { detail: 2 });
  expect(rowOf(grid, "b").contains(within(grid).getByRole("textbox", { name: "LABEL" }))).toBe(
    true,
  );
});
