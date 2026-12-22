import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { MemoryBackend } from "./backend/memory";
import { useSettings } from "./settings/store";
import { openApp, startApp } from "./test/app";
import { songProject } from "./test/cues";

test("renders the six layout regions", async () => {
  const { user } = await startApp();
  await user.click(screen.getByRole("button", { name: "New Project" }));
  for (const id of [
    "track-panel",
    "cue-type-bar",
    "timeline",
    "lower-panel",
    "side-panel",
    "transport-bar",
  ]) {
    expect(screen.getByTestId(id)).toBeTruthy();
  }
});

test("Mod+T swaps the track details for the breakdown, and the choice is saved", async () => {
  const backend = new MemoryBackend();
  const save = vi.spyOn(backend, "saveSettings");
  const { user } = await openApp(songProject(), backend);
  const lower = within(screen.getByTestId("lower-panel"));
  expect(lower.getByText("Audio file")).toBeTruthy();
  await user.keyboard("{Control>}t{/Control}");
  expect(lower.getByRole("region", { name: "Timeline breakdown" })).toBeTruthy();
  expect(lower.queryByText("Audio file")).toBeNull();
  await waitFor(() =>
    expect(save).toHaveBeenLastCalledWith(
      expect.objectContaining({ layout: expect.objectContaining({ breakdown: true }) }),
    ),
  );
});

// The waveform and the lower panel share 500 px from y = 100.
function waveformSharesFrom100() {
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
    const id = this.getAttribute("data-testid");
    const box = id === "timeline" ? [100, 300] : id === "lower-panel" ? [400, 200] : [0, 0];
    const [top = 0, height = 0] = box;
    return {
      top,
      height,
      bottom: top + height,
      left: 0,
      right: 0,
      width: 0,
      x: 0,
      y: top,
    } as DOMRect;
  });
}

test("dragging the divider under the waveform changes its share and saves it", async () => {
  const backend = new MemoryBackend();
  const save = vi.spyOn(backend, "saveSettings");
  await openApp(songProject(), backend);
  waveformSharesFrom100();
  const divider = screen.getByRole("separator", { name: "Resize the waveform" });
  fireEvent.pointerDown(divider, { button: 0, clientY: 400 });
  fireEvent.pointerMove(window, { clientY: 450 });
  fireEvent.pointerUp(window, { clientY: 450 });
  await waitFor(() =>
    expect(useSettings.getState().settings.layout.timelineShare).toBeCloseTo(0.7),
  );
  await waitFor(() => expect(save).toHaveBeenCalled());

  fireEvent.pointerDown(divider, { button: 0, clientY: 450 });
  fireEvent.pointerMove(window, { clientY: 590 });
  fireEvent.pointerUp(window, { clientY: 590 });
  await waitFor(() => expect(useSettings.getState().settings.layout.timelineShare).toBe(0.8));

  divider.focus();
  fireEvent.keyDown(divider, { key: "ArrowUp" });
  expect(useSettings.getState().settings.layout.timelineShare).toBeCloseTo(0.75);
  vi.restoreAllMocks();
});

function sidePanelEndsAt(right: number) {
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
    const side = this.getAttribute("data-testid") === "side-panel";
    return {
      left: 0,
      right: side ? right : 0,
      top: 0,
      bottom: 0,
      width: 0,
      height: 0,
      x: 0,
      y: 0,
    } as DOMRect;
  });
}

const sideWidth = () => useSettings.getState().settings.layout.sideWidth;

test("the arrow keys on the cue list edge widen and narrow it by 16 px, within 300 to 720", async () => {
  await openApp(songProject());
  const edge = screen.getByRole("separator", { name: "Resize the cue list" });
  expect(edge.getAttribute("aria-valuenow")).toBe("360");
  edge.focus();
  fireEvent.keyDown(edge, { key: "ArrowLeft" });
  expect(sideWidth()).toBe(376);
  for (let i = 0; i < 6; i += 1) fireEvent.keyDown(edge, { key: "ArrowRight" });
  expect(sideWidth()).toBe(300);
  for (let i = 0; i < 40; i += 1) fireEvent.keyDown(edge, { key: "ArrowLeft" });
  expect(sideWidth()).toBe(720);
});

test("dragging the cue list edge to the left widens it and saves the width on release", async () => {
  const backend = new MemoryBackend();
  const save = vi.spyOn(backend, "saveSettings");
  await openApp(songProject(), backend);
  sidePanelEndsAt(1280);
  const edge = screen.getByRole("separator", { name: "Resize the cue list" });
  fireEvent.pointerDown(edge, { button: 0, clientX: 920 });
  fireEvent.pointerMove(window, { clientX: 780 });
  expect(sideWidth()).toBe(360);
  fireEvent.pointerUp(window, { clientX: 780 });
  expect(sideWidth()).toBe(500);
  await waitFor(() =>
    expect(save).toHaveBeenLastCalledWith(
      expect.objectContaining({ layout: expect.objectContaining({ sideWidth: 500 }) }),
    ),
  );

  fireEvent.pointerDown(edge, { button: 0, clientX: 780 });
  fireEvent.pointerMove(window, { clientX: 100 });
  fireEvent.pointerUp(window, { clientX: 100 });
  expect(sideWidth()).toBe(720);
  vi.restoreAllMocks();
});

test("a cancelled drag or Escape keeps the cue list width it had", async () => {
  const backend = new MemoryBackend();
  await openApp(songProject(), backend);
  const save = vi.spyOn(backend, "saveSettings");
  sidePanelEndsAt(1280);
  const edge = screen.getByRole("separator", { name: "Resize the cue list" });
  const shell = edge.closest<HTMLElement>(".shell");
  fireEvent.pointerDown(edge, { button: 0, clientX: 920 });
  fireEvent.pointerMove(window, { clientX: 700 });
  expect(shell?.style.getPropertyValue("--side-width")).toBe("580px");
  fireEvent.pointerCancel(window, { clientX: 700 });
  expect(shell?.style.getPropertyValue("--side-width")).toBe("360px");

  fireEvent.pointerDown(edge, { button: 0, clientX: 920 });
  fireEvent.pointerMove(window, { clientX: 700 });
  fireEvent.keyDown(window, { key: "Escape" });
  fireEvent.pointerUp(window, { clientX: 700 });
  expect(shell?.style.getPropertyValue("--side-width")).toBe("360px");
  expect(sideWidth()).toBe(360);
  expect(save).not.toHaveBeenCalled();
  vi.restoreAllMocks();
});

test("in a narrow window the cue list edge reports and keeps the width the window has room for", async () => {
  await openApp(songProject());
  const edge = screen.getByRole("separator", { name: "Resize the cue list" });
  for (let i = 0; i < 30; i += 1) fireEvent.keyDown(edge, { key: "ArrowLeft" });
  expect(sideWidth()).toBe(720);
  // 1024 px wide with a 220 px track column: the waveform keeps 400 px, 404 px are left.
  vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockImplementation(function (
    this: HTMLElement,
  ) {
    return this.classList.contains("shell") ? 1024 : 0;
  });
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
    const tracks = this.getAttribute("data-testid") === "track-panel";
    return {
      left: 0,
      right: 0,
      top: 0,
      bottom: 0,
      width: tracks ? 220 : 0,
      height: 0,
      x: 0,
      y: 0,
    } as DOMRect;
  });
  fireEvent(window, new Event("resize"));
  expect(edge.getAttribute("aria-valuenow")).toBe("404");
  expect(edge.getAttribute("aria-valuemax")).toBe("404");
  fireEvent.keyDown(edge, { key: "ArrowLeft" });
  expect(sideWidth()).toBe(404);
  fireEvent.keyDown(edge, { key: "ArrowRight" });
  expect(sideWidth()).toBe(388);
  vi.restoreAllMocks();
});

test("pressing on the cue list edge gives it the keyboard", async () => {
  await openApp(songProject());
  const edge = screen.getByRole("separator", { name: "Resize the cue list" });
  fireEvent.pointerDown(edge, { button: 0, clientX: 920 });
  expect(document.activeElement).toBe(edge);
  fireEvent.pointerUp(window, { clientX: 920 });
  expect(document.activeElement).toBe(edge);
});

test("pressing on the waveform edge gives it the keyboard", async () => {
  await openApp(songProject());
  const edge = screen.getByRole("separator", { name: "Resize the waveform" });
  fireEvent.pointerDown(edge, { button: 0, clientY: 400 });
  expect(document.activeElement).toBe(edge);
  fireEvent.pointerUp(window, { clientY: 400 });
  expect(document.activeElement).toBe(edge);
});

test("after a drag neither divider keeps the keyboard, so the arrow shortcuts work again", async () => {
  await openApp(songProject());
  waveformSharesFrom100();
  const waveform = screen.getByRole("separator", { name: "Resize the waveform" });
  fireEvent.pointerDown(waveform, { button: 0, clientY: 400 });
  fireEvent.pointerMove(window, { clientY: 450 });
  fireEvent.pointerUp(window, { clientY: 450 });
  expect(document.activeElement).not.toBe(waveform);
  vi.restoreAllMocks();

  sidePanelEndsAt(1280);
  const side = screen.getByRole("separator", { name: "Resize the cue list" });
  fireEvent.pointerDown(side, { button: 0, clientX: 920 });
  fireEvent.pointerMove(window, { clientX: 800 });
  fireEvent.pointerUp(window, { clientX: 800 });
  expect(document.activeElement).not.toBe(side);
  vi.restoreAllMocks();
});

test("an arrow with a modifier on a focused divider is left to the shortcuts", async () => {
  await openApp(songProject());
  const waveform = screen.getByRole("separator", { name: "Resize the waveform" });
  waveform.focus();
  fireEvent.keyDown(waveform, { key: "ArrowUp", altKey: true });
  expect(useSettings.getState().settings.layout.timelineShare).toBe(0.6);
  const side = screen.getByRole("separator", { name: "Resize the cue list" });
  side.focus();
  for (const modifier of ["altKey", "shiftKey", "ctrlKey", "metaKey"]) {
    fireEvent.keyDown(side, { key: "ArrowLeft", [modifier]: true });
  }
  expect(sideWidth()).toBe(360);
});

test("after New Project the keyboard is on New Track, not lost with the start screen", async () => {
  const { user } = await startApp();
  screen.getByRole("button", { name: "New Project" }).focus();
  await user.keyboard("{Enter}");
  expect(document.activeElement).toBe(screen.getByRole("button", { name: "New Track" }));
});

test("an opened project puts the keyboard on New Track too", async () => {
  await openApp(songProject());
  expect(document.activeElement).toBe(screen.getByRole("button", { name: "New Track" }));
});
