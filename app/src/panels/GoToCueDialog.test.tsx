import { act, screen, waitFor } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { MemoryBackend } from "../backend/memory";
import { useDocument } from "../document/store";
import { openApp } from "../test/app";
import { cueOf, songProject } from "../test/cues";
import { createMockTransport } from "../transport/mock";
import { useUi } from "./ui";

class FakeResizeObserver {
  observe() {}
  unobserve() {}
  disconnect() {}
}

beforeEach(() => {
  vi.stubGlobal("ResizeObserver", FakeResizeObserver);
  Element.prototype.scrollIntoView = () => {};
});

async function openDialog() {
  const base = songProject();
  const doc = {
    ...base,
    cues: [
      cueOf(base, "a", 30, 0, { number: "4" }),
      cueOf(base, "b", 90, 1, { number: "12.5" }),
      cueOf(base, "c", 150, 0, { number: "10" }),
      cueOf(base, "d", 180, 1, { number: "10.5" }),
    ],
  };
  const transport = createMockTransport(() => 0);
  const app = await openApp(doc, new MemoryBackend(), transport);
  await waitFor(() => expect(transport.getState().sampleRate).toBe(48000));
  act(() => useUi.setState({ goToCueOpen: true }));
  return { ...app, transport, field: screen.getByRole("textbox", { name: "Cue number" }) };
}

test("Enter moves the playhead to the cue with that number and selects it", async () => {
  const { user, transport, field } = await openDialog();
  await user.type(field, "12.5{Enter}");
  expect(transport.getState().positionSamples).toBe(90 * 1600);
  expect(useDocument.getState().selectedCueIds).toEqual(["b"]);
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("an unknown number says so and keeps the dialog open", async () => {
  const { user, field } = await openDialog();
  await user.type(field, "7{Enter}");
  expect(screen.getByRole("alert").textContent).toBe("No cue on this track has the number 7.");
  expect(screen.getByRole("dialog")).toBeTruthy();
});

test.each([["1e1"], ["0x10"], ["1e1 "], ["+10"], ["10."], ["ten"]])(
  "%j is not a cue number, so it finds nothing",
  async (typed) => {
    const { user, field, transport } = await openDialog();
    await user.type(field, `${typed}{Enter}`);
    expect(screen.getByRole("alert").textContent).toBe(
      `No cue on this track has the number ${typed.trim()}.`,
    );
    expect(transport.getState().positionSamples).toBe(0);
    expect(screen.getByRole("dialog")).toBeTruthy();
  },
);

test.each([
  [" 10 ", 150],
  ["10", 150],
  ["010", 150],
  ["10,5", 180],
  ["10.50", 180],
])("%j goes to the cue with that number", async (typed, frame) => {
  const { user, field, transport } = await openDialog();
  await user.type(field, `${typed}{Enter}`);
  expect(transport.getState().positionSamples).toBe(frame * 1600);
  expect(screen.queryByRole("dialog")).toBeNull();
});
