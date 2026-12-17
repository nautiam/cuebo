import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { MemoryBackend } from "../backend/memory";
import type { Cue, FrameRate, ProjectDocument } from "../backend/port";
import { useCueSession } from "../cues/session";
import { useDocument } from "../document/store";
import { trackLength } from "../project/mediaCache";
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

// One track of 60 s; at 30 fps an offset of 108 000 frames is 01:00:00:00.
function project(rows: Row[], rate: FrameRate = "30", offsetFrames = 108000): ProjectDocument {
  const base = sampleProject(["/music/song.wav"]);
  const track = {
    ...(base.tracks[0] as ProjectDocument["tracks"][number]),
    frameRate: rate,
    offsetFrames,
  };
  const cues: Cue[] = rows.map(([id, frame, extra = {}]) => ({
    id,
    trackId: track.id,
    frame,
    typeId: base.cueTypes[0]?.id ?? "",
    label: id,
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
  return { ...base, tracks: [track], cues };
}

async function show(doc: ProjectDocument) {
  const transport = createMockTransport(() => 0);
  const app = await openApp(doc, new MemoryBackend(), transport);
  const id = doc.tracks[0]?.id ?? "";
  // The length of the track is what tells a time after its end.
  await waitFor(() => expect(trackLength(id)).not.toBeNull());
  return { ...app, grid: screen.getByRole("grid", { name: "Cues" }) };
}

const cell = (grid: HTMLElement, id: string) =>
  grid.querySelector<HTMLElement>(`[data-cue-id="${id}"] [data-cell="time"]`) as HTMLElement;
const cueOf = (id: string) => useDocument.getState().document.cues.find((cue) => cue.id === id);
const editing = () => useCueSession.getState().editing;
const rowOrder = (grid: HTMLElement) =>
  [...grid.querySelectorAll<HTMLElement>("[data-cue-id]")].map((row) => row.dataset.cueId);

async function type(app: Awaited<ReturnType<typeof show>>, id: string, text: string) {
  fireEvent.doubleClick(cell(app.grid, id));
  const input = within(cell(app.grid, id)).getByRole("textbox", { name: "TIME" });
  await app.user.clear(input);
  await app.user.type(input, `${text}{Enter}`);
}

test("the time is typed with the track's offset, as it is shown", async () => {
  const app = await show(project([["a", 30]]));
  expect(cell(app.grid, "a").textContent).toBe("01:00:01:00");
  await type(app, "a", "00:00:10:00");
  expect(within(cell(app.grid, "a")).getByRole("alert").textContent).toBe(
    "This time is before the start of the track.",
  );
  expect(cueOf("a")?.frame).toBe(30);
  const input = within(cell(app.grid, "a")).getByRole("textbox", { name: "TIME" });
  await app.user.clear(input);
  await app.user.type(input, "01:00:10:00{Enter}");
  expect(cueOf("a")?.frame).toBe(300);
  expect(editing()).toBeNull();
  expect(cell(app.grid, "a").textContent).toBe("01:00:10:00");
});

test("a time after the end of the track is refused", async () => {
  const app = await show(project([["a", 30]]));
  await type(app, "a", "01:01:10:00");
  expect(within(cell(app.grid, "a")).getByRole("alert").textContent).toBe(
    "This time is after the end of the track.",
  );
  expect(cueOf("a")?.frame).toBe(30);
});

test("text that is not a time turns the cell red and changes nothing; Escape gives the old one back", async () => {
  const app = await show(project([["a", 30]]));
  const before = useDocument.getState().document;
  await type(app, "a", "soon");
  const input = within(cell(app.grid, "a")).getByRole("textbox", { name: "TIME" });
  expect(input.getAttribute("aria-invalid")).toBe("true");
  expect(within(cell(app.grid, "a")).getByRole("alert").textContent).toBe(
    "Write a time as HH:MM:SS:FF.",
  );
  expect(useDocument.getState().document).toBe(before);
  await app.user.keyboard("{Escape}");
  expect(editing()).toBeNull();
  expect(cell(app.grid, "a").textContent).toBe("01:00:01:00");
  expect(useDocument.getState().document).toBe(before);
});

test("a follow-on cue's time cannot be typed, and says why", async () => {
  const app = await show(
    project([
      ["a", 30],
      ["b", 60, { trigger: { kind: "withPrevious", delaySeconds: 1 } }],
    ]),
  );
  const time = cell(app.grid, "b");
  expect(time.getAttribute("aria-readonly")).toBe("true");
  expect(time.title).toBe("A follow-on cue's time comes from the cue it follows.");
  fireEvent.doubleClick(time);
  expect(editing()).toBeNull();
  fireEvent.keyDown(time, { key: "Enter" });
  expect(editing()).toBeNull();
  // A TC cue is not read-only.
  expect(cell(app.grid, "a").getAttribute("aria-readonly")).toBeNull();
});

test("one change is one undo step, and undo puts the old time back", async () => {
  const app = await show(project([["a", 30]]));
  const steps = useDocument.getState().history.past.length;
  await type(app, "a", "01:00:05:00");
  expect(cueOf("a")?.frame).toBe(150);
  expect(useDocument.getState().history.past.length).toBe(steps + 1);
  act(() => useDocument.getState().undo());
  expect(cueOf("a")?.frame).toBe(30);
});

test("Show Mode does not open the cell, and the document stays", async () => {
  const app = await show(project([["a", 30]]));
  const before = useDocument.getState().document;
  await act(() => setShowMode(true));
  fireEvent.doubleClick(cell(app.grid, "a"));
  expect(editing()).toBeNull();
  expect(useDocument.getState().document).toBe(before);
});

test("the list orders itself by the new time, and the cue stays selected", async () => {
  const app = await show(
    project([
      ["a", 30],
      ["b", 90],
      ["c", 150],
    ]),
  );
  act(() => useDocument.getState().selectCues(["a"], "a"));
  expect(rowOrder(app.grid)).toEqual(["a", "b", "c"]);
  await type(app, "a", "01:00:06:00");
  expect(rowOrder(app.grid)).toEqual(["b", "c", "a"]);
  expect(useDocument.getState().selectedCueIds).toEqual(["a"]);
});

test("29.97 drop-frame takes a time written with a semicolon", async () => {
  // 01:00:00;00 at 29.97 drop-frame is frame 107 892.
  const app = await show(project([["a", 30]], "29.97", 107892));
  // The list writes every field with a colon; typing takes a semicolon too.
  expect(cell(app.grid, "a").textContent).toBe("01:00:01:00");
  await type(app, "a", "01:00:10;00");
  // Ten seconds of drop-frame timecode within the first minute: 10 × 30 frames.
  expect(cueOf("a")?.frame).toBe(300);
  await type(app, "a", "01:01:00;00");
  // The first two frame numbers of minute 1 are dropped: 01:01:00;02 comes after 00:59;29.
  expect(within(cell(app.grid, "a")).getByRole("alert").textContent).toBe(
    "Drop-frame timecode skips this frame number.",
  );
});

test("Tab from TIME applies it and opens the next cell of the row; Down goes to the next TIME", async () => {
  const app = await show(
    project([
      ["a", 30],
      ["b", 90],
    ]),
  );
  fireEvent.doubleClick(cell(app.grid, "a"));
  const input = within(cell(app.grid, "a")).getByRole("textbox", { name: "TIME" });
  await app.user.clear(input);
  await app.user.type(input, "01:00:02:00{Tab}");
  expect(cueOf("a")?.frame).toBe(60);
  expect(editing()?.cueId).toBe("a");
  expect(editing()?.cell).not.toBe("time");
  await app.user.keyboard("{Escape}");
  fireEvent.doubleClick(cell(app.grid, "a"));
  await app.user.keyboard("{ArrowDown}");
  expect(editing()).toEqual({ cueId: "b", cell: "time" });
});
