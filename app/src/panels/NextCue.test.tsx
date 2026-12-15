import { act, screen, waitFor, within } from "@testing-library/react";
import { expect, test } from "vitest";
import { MemoryBackend } from "../backend/memory";
import { openApp } from "../test/app";
import { cueOf, songProject } from "../test/cues";
import { createMockTransport } from "../transport/mock";

async function showNext(label: string) {
  const base = songProject();
  const doc = { ...base, cues: [cueOf(base, "a", 150, 1, { label })] };
  const transport = createMockTransport(() => 0);
  await openApp(doc, new MemoryBackend(), transport);
  await waitFor(() => expect(transport.getState().sampleRate).toBe(48000));
  act(() => transport.seek(187200));
  return within(screen.getByRole("region", { name: "Next cue" }));
}

test("names the next cue by type and label, with a large countdown", async () => {
  const next = await showNext("Thunder");
  expect(next.getByText("Sound")).toBeTruthy();
  expect(next.getByText("Thunder")).toBeTruthy();
  expect(next.getByText("1.1s").className).toContain("next-cue-countdown");
});

test("a next cue without a label shows its type alone", async () => {
  const next = await showNext("");
  expect(next.getByText("Sound")).toBeTruthy();
  expect(next.queryByTestId("next-cue-label")).toBeNull();
});
