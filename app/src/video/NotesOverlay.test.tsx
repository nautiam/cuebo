import { act, render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import {
  type Cue,
  type CueType,
  DEFAULT_VIDEO_SETTINGS,
  type NotesOverlaySettings,
} from "../backend/port";
import { fitFontSize, NotesOverlay } from "./NotesOverlay";

const types: CueType[] = [
  { id: "light", name: "Lighting", color: "#F2B33D", hidden: false, locked: false, osc: "" },
  { id: "sound", name: "Sound", color: "#4C8DFF", hidden: false, locked: false, osc: "" },
];

function cue(id: string, frame: number, more: Partial<Cue> = {}): Cue {
  return {
    id,
    trackId: "t1",
    frame,
    typeId: "light",
    label: "",
    number: null,
    fadeUp: null,
    fadeDown: null,
    fadeToNext: false,
    note: "",
    trigger: null,
    osc: "",
    command: "",
    ...more,
  };
}

// At 25 fps: 1 s is frame 25.
const cues = [
  cue("a", 25, { number: "1", note: "House to half" }),
  cue("b", 50, { number: "2", note: "", typeId: "sound" }),
  cue("c", 100, { number: "3.5", note: "Blackout", typeId: "sound" }),
  cue("d", 150, { note: "No number" }),
];

function show(seconds: number, patch: Partial<NotesOverlaySettings> = {}) {
  return render(
    <NotesOverlay
      cues={cues}
      seconds={seconds}
      frameRate="25"
      cueTypes={types}
      settings={{ ...DEFAULT_VIDEO_SETTINGS.notesOverlay, enabled: true, ...patch }}
    />,
  );
}

const note = () => screen.queryByTestId("notes-overlay-text");

test("shows the note of the cue just passed, with its cue ID first", () => {
  show(1.5);
  expect(note()?.textContent).toBe("1 House to half");
  // The cue counts from its own frame on.
  show(4);
  expect(screen.getAllByTestId("notes-overlay-text").at(-1)?.textContent).toBe("3.5 Blackout");
});

test("without the cue ID, only the note", () => {
  show(1.5, { showCueId: false });
  expect(note()?.textContent).toBe("House to half");
});

test("a cue without a number shows its note alone, even with the cue ID on", () => {
  show(7);
  expect(note()?.textContent).toBe("No number");
});

test("nothing before the first cue", () => {
  const { container } = show(0.5);
  expect(note()).toBeNull();
  expect(container.firstChild).toBeNull();
});

test("nothing when the cue just passed has no note, even if an earlier one has", () => {
  show(2.5);
  expect(note()).toBeNull();
});

test("nothing when the overlay is off", () => {
  show(1.5, { enabled: false });
  expect(note()).toBeNull();
});

test("the cues are taken in time order whatever order they come in", () => {
  render(
    <NotesOverlay
      cues={[...cues].reverse()}
      seconds={2.5}
      frameRate="25"
      cueTypes={types}
      settings={{ ...DEFAULT_VIDEO_SETTINGS.notesOverlay, enabled: true }}
    />,
  );
  expect(note()).toBeNull();
});

test("the colour of the text follows the setting", () => {
  show(1.5, { color: "cueType" });
  expect(note()?.style.color).toBe("rgb(242, 179, 61)");
  show(4, { color: "cueType" });
  expect(screen.getAllByTestId("notes-overlay-text").at(-1)?.style.color).toBe("rgb(76, 141, 255)");
});

test("black and white are black and white", () => {
  const { unmount } = show(1.5, { color: "black" });
  expect(note()?.style.color).toBe("rgb(0, 0, 0)");
  unmount();
  show(1.5, { color: "white" });
  expect(note()?.style.color).toBe("rgb(255, 255, 255)");
});

test("the size, the alignment and the background follow the settings", () => {
  show(1.5, { fontSize: 72, align: "top", background: "#11223366" });
  const text = note() as HTMLElement;
  expect(text.style.fontSize).toBe("72px");
  expect(text.style.backgroundColor).toBe("rgba(17, 34, 51, 0.4)");
  const box = screen.getByTestId("notes-overlay");
  expect(box.dataset.align).toBe("top");
});

test("fitting steps the size down until the text fits, and not below 12", () => {
  expect(fitFontSize(48, () => true)).toBe(48);
  expect(fitFontSize(48, (size) => size <= 30)).toBe(30);
  expect(fitFontSize(48, () => false)).toBe(12);
});

afterEach(() => {
  vi.unstubAllGlobals();
});

// jsdom lays nothing out: the box is `width` wide and the text 4 px wide per pixel of its size.
function fakeLayout(width: { value: number }) {
  const box = vi.spyOn(HTMLElement.prototype, "clientWidth", "get");
  box.mockImplementation(function (this: HTMLElement) {
    return this.classList.contains("notes-overlay") ? width.value : 0;
  });
  const height = vi.spyOn(HTMLElement.prototype, "clientHeight", "get");
  height.mockImplementation(function (this: HTMLElement) {
    return this.classList.contains("notes-overlay") ? 1000 : 0;
  });
  const text = vi.spyOn(HTMLElement.prototype, "scrollWidth", "get");
  text.mockImplementation(function (this: HTMLElement) {
    return this.classList.contains("notes-overlay-text")
      ? Number.parseFloat(this.style.fontSize) * 4
      : 0;
  });
}

test("turning the overlay on after it was drawn off fits the text again", () => {
  fakeLayout({ value: 100 });
  const props = {
    cues,
    seconds: 1.5,
    frameRate: "25" as const,
    cueTypes: types,
    settings: { ...DEFAULT_VIDEO_SETTINGS.notesOverlay, enabled: false },
  };
  const { rerender } = render(<NotesOverlay {...props} />);
  expect(note()).toBeNull();
  rerender(<NotesOverlay {...props} settings={{ ...props.settings, enabled: true }} />);
  // 48, 43, 38, 34, 30, 27, then 24: the first that is 100 px wide or less.
  expect(note()?.style.fontSize).toBe("24px");
});

test("a box that changes size fits the text again", () => {
  const width = { value: 400 };
  fakeLayout(width);
  const seen: ResizeObserverCallback[] = [];
  vi.stubGlobal(
    "ResizeObserver",
    class {
      constructor(callback: ResizeObserverCallback) {
        seen.push(callback);
      }
      observe() {}
      unobserve() {}
      disconnect() {}
    },
  );
  show(1.5);
  expect(note()?.style.fontSize).toBe("48px");
  width.value = 100;
  act(() => {
    for (const callback of seen) callback([], {} as ResizeObserver);
  });
  expect(note()?.style.fontSize).toBe("24px");
});
