import { act, fireEvent, render } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { MemoryBackend } from "../backend/memory";
import type { Cue } from "../backend/port";
import { followerOrder } from "../document/followers";
import { useDocument } from "../document/store";
import { boot } from "../services";
import { sampleProject } from "../test/app";
import { CueLayer } from "./CueLayer";
import type { View } from "./geometry";

vi.mock("../document/followers", async (original) => {
  const actual = await original<typeof import("../document/followers")>();
  return { ...actual, followerOrder: vi.fn(actual.followerOrder) };
});

// 48 kHz, 30 fps, 480 samples per pixel: one second is 100 px, and 10 px is 3 frames.
const view: View = { startSample: 0, samplesPerPixel: 480, widthPx: 800 };

async function showLayer(
  rows: [id: string, frame: number, extra?: Partial<Cue>][],
  shownView: View = view,
) {
  await boot(new MemoryBackend(), "en");
  const base = sampleProject(["/music/song.wav"]);
  const track = base.tracks[0];
  if (!track) throw new Error("no track");
  const cues: Cue[] = rows.map(([id, frame, extra = {}]) => ({
    id,
    trackId: track.id,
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
  act(() => {
    useDocument.getState().reset({ ...base, cues }, true);
    useDocument.getState().selectTrack(track.id);
  });
  render(
    <CueLayer
      view={shownView}
      track={track}
      sampleRate={48000}
      maxFrame={1799}
      playhead={() => 0}
      onSeek={vi.fn()}
      onEdit={() => {}}
    />,
  );
  return { color: base.cueTypes[0]?.color ?? "" };
}

const marker = (id: string) =>
  document.querySelector<HTMLElement>(`[data-cue-id="${id}"]`) as HTMLElement;
const link = (id: string) => document.querySelector<HTMLElement>(`[data-follower-id="${id}"]`);
const cueOf = (id: string) => useDocument.getState().document.cues.find((cue) => cue.id === id);

test("a follower shows a link to its anchor", async () => {
  const { color } = await showLayer([
    ["a", 30],
    ["b", 60, { trigger: { kind: "withPrevious", delaySeconds: 1 } }],
    ["c", 120],
  ]);
  const shown = link("b");
  expect(shown).toBeTruthy();
  expect(shown?.dataset.anchorId).toBe("a");
  expect(shown?.style.getPropertyValue("--marker")).toBe(color);
  // From the anchor's frame to the follower's: 100 px to 200 px.
  expect(shown?.style.transform).toBe("translateX(100px)");
  expect(shown?.style.width).toBe("100px");
  expect(link("a")).toBeNull();
  expect(link("c")).toBeNull();
});

test("dragging a follower keeps it following", async () => {
  await showLayer([
    ["a", 30],
    ["b", 60, { trigger: { kind: "withPrevious", delaySeconds: 1 } }],
  ]);
  fireEvent.pointerDown(marker("b"), { button: 0, clientX: 200 });
  fireEvent.pointerMove(window, { clientX: 210 });
  // While dragging the link stretches with the pin.
  expect(link("b")?.style.width).toBe("110px");
  fireEvent.pointerUp(window, { clientX: 210 });
  const moved = cueOf("b");
  expect(moved?.frame).toBe(63);
  expect(moved?.trigger?.kind).toBe("withPrevious");
  expect(moved?.trigger?.delaySeconds).toBeCloseTo(1.1, 5);
  expect(link("b")?.style.width).toBe("110px");
});

// Ordering every cue on each pointer move made dragging slow on large tracks.
test("dragging on a track with no followers orders nothing", async () => {
  await showLayer([
    ["a", 30],
    ["b", 60],
    ["c", 120],
  ]);
  vi.mocked(followerOrder).mockClear();
  fireEvent.pointerDown(marker("b"), { button: 0, clientX: 200 });
  for (const x of [205, 210, 215]) fireEvent.pointerMove(window, { clientX: x });
  fireEvent.pointerUp(window, { clientX: 215 });
  expect(followerOrder).not.toHaveBeenCalled();
});

test("dragging a cue of a type with no followers keeps the links as they are", async () => {
  const other = sampleProject(["/music/song.wav"]).cueTypes[1]?.id ?? "";
  await showLayer([
    ["a", 30],
    ["b", 60, { trigger: { kind: "withPrevious", delaySeconds: 1 } }],
    ["x", 90, { typeId: other }],
  ]);
  vi.mocked(followerOrder).mockClear();
  fireEvent.pointerDown(marker("x"), { button: 0, clientX: 300 });
  for (const x of [305, 310, 315]) fireEvent.pointerMove(window, { clientX: x });
  expect(followerOrder).not.toHaveBeenCalled();
  expect(link("b")?.style.width).toBe("100px");
  fireEvent.pointerUp(window, { clientX: 315 });
});

// Zoomed out on a long track, thousands of links no one can see made every edit slower.
test("a link narrower than a pixel is not drawn", async () => {
  // One second is 1 px: 3 frames is a tenth of a pixel, 60 frames is 2 px.
  await showLayer(
    [
      ["a", 30],
      ["b", 33, { trigger: { kind: "withPrevious", delaySeconds: 0.1 } }],
      ["c", 93, { trigger: { kind: "withPrevious", delaySeconds: 2 } }],
    ],
    { startSample: 0, samplesPerPixel: 48000, widthPx: 800 },
  );
  expect(marker("b")).toBeTruthy();
  expect(link("b")).toBeNull();
  expect(link("c")?.style.width).toBe("2px");
});
