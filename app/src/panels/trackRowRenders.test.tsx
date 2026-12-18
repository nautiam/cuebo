import { act, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import type { Track } from "../backend/port";
import { useDocument } from "../document/store";
import { openApp } from "../test/app";
import { songProject } from "../test/cues";

// Each track row asks once per render whether its videos are missing: that is the count.
const renders = vi.hoisted(() => new Map<string, number>());
vi.mock("./RelinkDialog", async (original) => {
  const real = await original<typeof import("./RelinkDialog")>();
  return {
    ...real,
    useMissingVideos: (track: Track | undefined) => {
      if (track) renders.set(track.id, (renders.get(track.id) ?? 0) + 1);
      return real.useMissingVideos(track);
    },
  };
});

test("selecting a track draws again only the rows whose selection changed", async () => {
  await openApp(songProject(6));
  await screen.findAllByRole("option");
  const tracks = useDocument.getState().document.tracks;
  const [first, second, ...others] = tracks.map((track) => track.id);
  act(() => useDocument.getState().selectTrack(first ?? null));
  const before = new Map(renders);

  act(() => useDocument.getState().selectTrack(second ?? null));

  const drawn = (id: string | undefined) =>
    (renders.get(id ?? "") ?? 0) - (before.get(id ?? "") ?? 0);
  expect(drawn(first)).toBeGreaterThan(0);
  expect(drawn(second)).toBeGreaterThan(0);
  expect(others.map(drawn)).toEqual(others.map(() => 0));
});
