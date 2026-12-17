import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { MemoryBackend } from "../backend/memory";
import { initI18n } from "../i18n";
import { openApp, sampleProject } from "../test/app";
import { useVideoWindow } from "./feed";
import { VideoWindowButton } from "./VideoWindowButton";
import { getVideoWindowControl, type VideoWindowControl } from "./windowBridge";

vi.mock("./windowBridge", () => ({ getVideoWindowControl: vi.fn(() => null) }));

// The shell's open/closed event is what the store follows.
function fakeControl(): VideoWindowControl {
  return {
    open: vi.fn(async () => useVideoWindow.setState({ open: true })),
    close: vi.fn(async () => useVideoWindow.setState({ open: false })),
    monitors: vi.fn(async () => []),
    sendFeed: vi.fn(async () => {}),
    onWindow: () => () => {},
  };
}

beforeEach(() => {
  initI18n("en");
});

afterEach(() => {
  useVideoWindow.setState({ open: false });
  vi.mocked(getVideoWindowControl).mockReturnValue(null);
});

test("without a shell there is no button", () => {
  const { container } = render(<VideoWindowButton />);
  expect(container.innerHTML).toBe("");
});

test("the button opens and closes the video window", async () => {
  const control = fakeControl();
  vi.mocked(getVideoWindowControl).mockReturnValue(control);
  render(<VideoWindowButton />);
  const button = screen.getByRole("button", { name: "Open the video window" });
  expect(button.getAttribute("aria-pressed")).toBe("false");
  await act(async () => fireEvent.click(button));
  expect(control.open).toHaveBeenCalledTimes(1);
  const pressed = screen.getByRole("button", { name: "Close the video window" });
  expect(pressed.getAttribute("aria-pressed")).toBe("true");
  await act(async () => fireEvent.click(pressed));
  expect(control.close).toHaveBeenCalledTimes(1);
  expect(screen.getByRole("button", { name: "Open the video window" })).toBeTruthy();
});

test("Window › Video Window in the macOS menu opens and closes the window", async () => {
  const control = fakeControl();
  vi.mocked(getVideoWindowControl).mockReturnValue(control);
  const backend = new MemoryBackend();
  await openApp(sampleProject(), backend);
  await act(async () => backend.chooseMenuItem("toggleVideoWindow"));
  expect(control.open).toHaveBeenCalledTimes(1);
  await act(async () => backend.chooseMenuItem("toggleVideoWindow"));
  expect(control.close).toHaveBeenCalledTimes(1);
});

test("the button speaks Vietnamese", () => {
  vi.mocked(getVideoWindowControl).mockReturnValue(fakeControl());
  initI18n("vi");
  render(<VideoWindowButton />);
  expect(screen.getByRole("button", { name: "Mở cửa sổ video" })).toBeTruthy();
  act(() => useVideoWindow.setState({ open: true }));
  expect(screen.getByRole("button", { name: "Đóng cửa sổ video" })).toBeTruthy();
});
