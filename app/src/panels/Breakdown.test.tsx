import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { MemoryBackend } from "../backend/memory";
import type { ProjectDocument } from "../backend/port";
import { useCueSession } from "../cues/session";
import { trackCues } from "../document/cueQueries";
import { useDocument } from "../document/store";
import { updateSection } from "../settings/store";
import { openApp } from "../test/app";
import { cueOf, songProject } from "../test/cues";
import { markers } from "../timeline/cueGeometry";
import type { View } from "../timeline/geometry";
import { useTimelineView } from "../timeline/viewStore";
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

beforeEach(() => {
  vi.stubGlobal("ResizeObserver", FakeResizeObserver);
  Element.prototype.scrollIntoView = () => {};
});

// 480 samples per pixel at 48 kHz and 30 fps: one frame is 10/3 px.
const view: View = { startSample: 0, samplesPerPixel: 480, widthPx: 800 };

async function showBreakdown() {
  const base = songProject();
  const doc: ProjectDocument = {
    ...base,
    cues: [cueOf(base, "a", 30, 0), cueOf(base, "b", 60, 1), cueOf(base, "c", 90, 0)],
  };
  const transport = createMockTransport(() => 0);
  await openApp(doc, new MemoryBackend(), transport);
  await waitFor(() => expect(transport.getState().sampleRate).toBe(48000));
  await act(() => updateSection("layout", { breakdown: true }));
  act(() => useTimelineView.setState({ view, sampleRate: 48000 }));
  return { doc, transport, breakdown: screen.getByRole("region", { name: "Timeline breakdown" }) };
}

const rowNames = (breakdown: HTMLElement) =>
  within(breakdown)
    .getAllByRole("listitem")
    .map((row) => row.getAttribute("aria-label"));

test("has one row per shown type, in type order", async () => {
  const { doc, breakdown } = await showBreakdown();
  act(() =>
    useDocument
      .getState()
      .setCueTypeShown(useDocument.getState().selectedTrackId, doc.cueTypes[2]?.id ?? "", false),
  );
  const names = doc.cueTypes.filter((_, index) => index !== 2).map((type) => type.name);
  expect(rowNames(breakdown)).toEqual(names);
});

test("marks sit at the same x as the markers on the waveform", async () => {
  const { doc, breakdown } = await showBreakdown();
  const state = useDocument.getState();
  const expected = markers(
    trackCues(state.document, state.selectedTrackId, null),
    state.document.cueTypes,
    view,
    48000,
    doc.tracks[0]?.frameRate ?? "30",
    [],
  );
  for (const marker of expected) {
    const mark = breakdown.querySelector<HTMLElement>(`[data-cue-id="${marker.cue.id}"]`);
    expect(mark?.style.transform).toBe(`translateX(${marker.x}px)`);
  }
});

test("clicking a mark selects the cue and moves the playhead to it", async () => {
  const { transport, breakdown } = await showBreakdown();
  const mark = breakdown.querySelector<HTMLElement>('[data-cue-id="b"]') as HTMLElement;
  fireEvent.click(mark);
  expect(useDocument.getState().selectedCueIds).toEqual(["b"]);
  expect(transport.getState().positionSamples).toBe(60 * 1600);
});

test("in solo only the soloed types have rows", async () => {
  const { doc, breakdown } = await showBreakdown();
  act(() => useCueSession.setState({ solo: [doc.cueTypes[1]?.id ?? ""] }));
  expect(rowNames(breakdown)).toEqual([doc.cueTypes[1]?.name]);
  expect(breakdown.querySelector('[data-cue-id="a"]')).toBeNull();
});

test("choosing one cue draws only a few marks again", async () => {
  const { breakdown } = await showBreakdown();
  const base = useDocument.getState().document;
  const cues = Array.from({ length: 240 }, (_, i) => cueOf(base, `m${i}`, i, i % 2));
  act(() => useDocument.setState({ document: { ...base, cues } }));
  expect(breakdown.querySelectorAll(".breakdown-mark")).toHaveLength(240);
  // formatTimecode runs once per mark or cue-list row drawn.
  const format = vi.mocked((await import("../timecode/timecode")).formatTimecode);
  format.mockClear();
  act(() => useDocument.getState().selectCues(["m10"], "m10"));
  expect(breakdown.querySelector('[data-cue-id="m10"]')?.getAttribute("aria-pressed")).toBe("true");
  expect(format.mock.calls.length).toBeLessThan(10);
});

test("a long fade at a deep zoom is cut a page past the view, its slope kept", async () => {
  const base = songProject();
  // A frame is 1600 samples, so the cue is 160 px in and its hour of fade 172.8M px long.
  const deep: View = { startSample: 39_999_840, samplesPerPixel: 1, widthPx: 800 };
  const doc: ProjectDocument = { ...base, cues: [cueOf(base, "a", 25_000, 0, { fadeUp: 3600 })] };
  const transport = createMockTransport(() => 0);
  await openApp(doc, new MemoryBackend(), transport);
  await waitFor(() => expect(transport.getState().sampleRate).toBe(48000));
  await act(() => updateSection("layout", { breakdown: true }));
  act(() => useTimelineView.setState({ view: deep, sampleRate: 48000 }));
  const breakdown = screen.getByRole("region", { name: "Timeline breakdown" });
  const fade = breakdown.querySelector<HTMLElement>('[data-cue-id="a"] .breakdown-fade');
  expect(fade?.style.width).toBe("1440px");
  const right = (100 * 1440) / 172_800_000;
  // Where the slope meets the cut: as far down as it is along the whole fade.
  const [, at] = /100% ([\d.e-]+)%, 100% 100%/.exec(fade?.style.clipPath ?? "") ?? [];
  expect(Number(at)).toBeCloseTo(right, 8);
});

test("a fade from a cue far left of a deep zoom is placed a page off, its slope kept in view", async () => {
  const base = songProject();
  // Parked halfway through the hour of fade: the cue is 86.4M px to the left.
  const deep: View = { startSample: 40_000_000 + 86_400_000, samplesPerPixel: 1, widthPx: 800 };
  const doc: ProjectDocument = { ...base, cues: [cueOf(base, "a", 25_000, 0, { fadeUp: 3600 })] };
  const transport = createMockTransport(() => 0);
  await openApp(doc, new MemoryBackend(), transport);
  await waitFor(() => expect(transport.getState().sampleRate).toBe(48000));
  await act(() => updateSection("layout", { breakdown: true }));
  act(() => useTimelineView.setState({ view: deep, sampleRate: 48000 }));
  const breakdown = screen.getByRole("region", { name: "Timeline breakdown" });
  const mark = breakdown.querySelector<HTMLElement>('[data-cue-id="a"]');
  const fade = mark?.querySelector<HTMLElement>(".breakdown-fade");
  const left = Number(/translateX\((-?[\d.e+]+)px\)/.exec(mark?.style.transform ?? "")?.[1]);
  const width = Number.parseFloat(fade?.style.width ?? "");
  expect(Math.abs(left)).toBeLessThan(30_000_000);
  expect(Math.abs(width)).toBeLessThan(30_000_000);
  // The slope at the view's left edge, as far down as that edge is along the fade: halfway.
  const [, top, bottom] =
    /polygon\(0(?:px)? ([\d.e-]+)%, 100% ([\d.e-]+)%, 100% 100%/.exec(fade?.style.clipPath ?? "") ??
    [];
  const along = (0 - left) / width;
  expect(Number(top) + (Number(bottom) - Number(top)) * along).toBeCloseTo(50, 3);
});
