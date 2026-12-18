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

test("dragging the divider under the waveform changes its share and saves it", async () => {
  const backend = new MemoryBackend();
  const save = vi.spyOn(backend, "saveSettings");
  await openApp(songProject(), backend);
  // The waveform and the lower panel share 500 px from y = 100.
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
