import { readFileSync } from "node:fs";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { expect, test, vi } from "vitest";
import { tauriControl, tauriSource, type VideoFeed } from "./windowBridge";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async () => undefined),
  isTauri: () => true,
}));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(async () => () => {}) }));

const source = (path: string) => readFileSync(new URL(path, import.meta.url), "utf8");

test("the bridge uses the shell's own commands and events", async () => {
  const feed = { trackId: null } as VideoFeed;
  await tauriControl.open();
  expect(invoke).toHaveBeenLastCalledWith("video_window_open");
  await tauriControl.close();
  expect(invoke).toHaveBeenLastCalledWith("video_window_close");
  await tauriControl.sendFeed(feed);
  expect(invoke).toHaveBeenLastCalledWith("video_window_feed", { feed });
  await tauriSource.setFullscreen(true);
  expect(invoke).toHaveBeenLastCalledWith("video_window_set_fullscreen", { fullscreen: true });
  await tauriSource.state();
  expect(invoke).toHaveBeenLastCalledWith("video_window_state");
  tauriControl.onWindow(() => {});
  tauriSource.onFeed(() => {});
  tauriSource.onTransport(() => {});
  tauriSource.onFullscreen(() => {});
  expect(vi.mocked(listen).mock.calls.map(([name]) => name)).toEqual([
    "video://window",
    "video://cues",
    "transport://state",
    "video://fullscreen",
  ]);
  const shell = source("../../src-tauri/src/video/window.rs");
  expect(shell).toContain('pub const WINDOW_EVENT: &str = "video://window";');
  expect(shell).toContain('pub const FEED_EVENT: &str = "video://cues";');
  expect(shell).toContain('pub const FULLSCREEN_EVENT: &str = "video://fullscreen";');
  expect(shell).toMatch(/pub fn video_window_feed\([^)]*\bfeed: VideoFeed\b/s);
  expect(shell).toMatch(/pub fn video_window_set_fullscreen\([^)]*\bfullscreen: bool\b/s);
});
