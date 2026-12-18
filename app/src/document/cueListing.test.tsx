import { act, waitFor } from "@testing-library/react";
import { expect, test } from "vitest";
import { MemoryBackend } from "../backend/memory";
import type { Cue } from "../backend/port";
import { openApp } from "../test/app";
import { cueOf, songProject } from "../test/cues";
import { createMockTransport } from "../transport/mock";
import { useDocument } from "./store";

// Counted, not timed: a busy machine changes neither number.
test("while it plays, the cues are listed once per edit, not once per frame", async () => {
  const doc = songProject();
  const cues = Array.from({ length: 40 }, (_, index) => cueOf(doc, `c${index}`, index * 30));
  let now = 0;
  const transport = createMockTransport(() => now);
  await openApp({ ...doc, cues }, new MemoryBackend(), transport);
  await waitFor(() => expect(transport.getState().trackId).not.toBeNull());

  let listings = 0;
  const counted = new Proxy(useDocument.getState().document.cues, {
    get(target, key, receiver) {
      if (key === "filter") listings += 1;
      return Reflect.get(target, key, receiver);
    },
  });
  const { document, selectedTrackId } = useDocument.getState();
  act(() => {
    useDocument.getState().reset({ ...document, cues: counted as Cue[] }, true);
    useDocument.getState().selectTrack(selectedTrackId);
  });
  expect(useDocument.getState().document.cues).toBe(counted);
  const afterOpen = listings;
  expect(afterOpen).toBeGreaterThan(0);

  act(() => transport.play());
  for (let frame = 0; frame < 30; frame += 1) {
    now += 1000 / 60;
    act(() => transport.tick());
  }
  expect(transport.getState().positionSamples).toBeGreaterThan(0);
  expect(listings).toBe(afterOpen);
});
