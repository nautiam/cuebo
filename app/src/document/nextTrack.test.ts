import { expect, test } from "vitest";
import { DEFAULT_SETTINGS, type Settings, type Track } from "../backend/port";
import { sampleProject } from "../test/app";
import { endOfTrackFor, nextTrackOf } from "./nextTrack";

const doc = sampleProject(["/a.wav", "/b.wav", "/c.wav"]);
const [first, second, third] = doc.tracks as [Track, Track, Track];

function settingsWith(endOfTrack: Settings["tracks"]["endOfTrack"]): Settings {
  return { ...DEFAULT_SETTINGS, tracks: { ...DEFAULT_SETTINGS.tracks, endOfTrack } };
}

test("the next track is the one after in the list", () => {
  expect(nextTrackOf(doc, first.id)).toBe(second);
  expect(nextTrackOf(doc, second.id)).toBe(third);
  // The list order counts, not the order the tracks were made in.
  const moved = { ...doc, tracks: [third, first, second] };
  expect(nextTrackOf(moved, third.id)).toBe(first);
});

test("the last track has no next track", () => {
  expect(nextTrackOf(doc, third.id)).toBeNull();
  expect(nextTrackOf(doc, null)).toBeNull();
  expect(nextTrackOf(doc, "gone")).toBeNull();
});

test("a track's own choice wins over the settings", () => {
  const own: Track = { ...first, endOfTrack: "advance" };
  expect(endOfTrackFor(own, settingsWith("playNext"))).toBe("advance");
  expect(endOfTrackFor({ ...first, endOfTrack: "stop" }, settingsWith("playNext"))).toBe("stop");
});

test("null follows the settings", () => {
  expect(first.endOfTrack).toBeNull();
  expect(endOfTrackFor(first, settingsWith("playNext"))).toBe("playNext");
  expect(endOfTrackFor(first, settingsWith("advance"))).toBe("advance");
  expect(endOfTrackFor(first, DEFAULT_SETTINGS)).toBe("stop");
});
