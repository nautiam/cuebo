import { act, render, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { MEMORY_STATUS, MemoryBackend } from "../backend/memory";
import type { TimecodeInStatus } from "../backend/port";
import { useDocument } from "../document/store";
import { boot } from "../services";
import { sampleProject } from "../test/app";
import { useEngineStatus } from "../transport/engineStatus";
import { Timeline } from "./Timeline";

class FakeResizeObserver {
  constructor(private readonly report: (entries: unknown[]) => void) {}
  observe(target: Element) {
    this.report([{ target, contentRect: { width: 800, height: 240 } }]);
  }
  unobserve() {}
  disconnect() {}
}

beforeEach(() => {
  vi.stubGlobal("ResizeObserver", FakeResizeObserver);
  useEngineStatus.setState({ status: null });
});

// One 60 s track at 48 kHz and 30 fps in an 800 px window: 3600 samples per pixel.
async function showTimeline() {
  await boot(new MemoryBackend(), "en");
  const doc = sampleProject(["/music/song.wav"]);
  const [track] = doc.tracks;
  act(() => {
    useDocument.getState().reset(doc, true);
    useDocument.getState().selectTrack(track?.id ?? null);
  });
  render(<Timeline positionSamples={0} onSeek={vi.fn()} />);
  await screen.findByTestId("timeline-wave");
  return { trackId: track?.id ?? "" };
}

const hears = (patch: Partial<TimecodeInStatus>) =>
  act(() =>
    useEngineStatus.setState({
      status: {
        ...MEMORY_STATUS,
        timecodeIn: {
          state: "locked",
          rate: "30",
          timecode: "00:00:10:00",
          problem: null,
          otherTrackId: null,
          ...patch,
        },
      },
    }),
  );
const needle = () => screen.queryByTestId("timeline-in-needle");

test("the second needle stands where the incoming timecode is, apart from the playhead", async () => {
  await showTimeline();
  expect(needle()).toBeNull();
  hears({});
  // 10 s is 480000 samples, 133.33 px at 3600 samples per pixel.
  expect(needle()?.getAttribute("style")).toContain("translateX(133.3");
  expect(needle()?.className).toContain("timeline-in-needle");
  expect(document.querySelector(".timeline-playhead:not(.timeline-in-needle)")).toBeTruthy();
});

test("it moves with the timecode and stays while the source freewheels", async () => {
  await showTimeline();
  hears({ timecode: "00:00:20:00" });
  expect(needle()?.getAttribute("style")).toContain("translateX(266.6");
  hears({ state: "freewheel", timecode: "00:00:30:00" });
  expect(needle()?.getAttribute("style")).toContain("translateX(400");
});

test("it is hidden when the source is not locked", async () => {
  await showTimeline();
  for (const state of ["off", "noSignal", "locking", "stopped"] as const) {
    hears({ state });
    expect(needle(), state).toBeNull();
  }
});

test("it is hidden when the timecode belongs to another track", async () => {
  await showTimeline();
  hears({ problem: "otherTrack", otherTrackId: "someone-else" });
  expect(needle()).toBeNull();
  hears({ problem: "rateMismatch" });
  expect(needle()).not.toBeNull();
});

test("it is hidden when the timecode falls outside the track", async () => {
  await showTimeline();
  hears({ timecode: "00:01:30:00" });
  expect(needle()).toBeNull();
  hears({ timecode: "10:00:00:00" });
  expect(needle()).toBeNull();
});
