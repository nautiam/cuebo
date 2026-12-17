import { act, cleanup, fireEvent, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { useCueSession } from "../cues/session";
import { addCueType } from "../document/cueTypes";
import { useDocument } from "../document/store";
import { updateSection } from "../settings/store";
import { openApp, sampleProject } from "../test/app";

class FakeResizeObserver {
  observe() {}
  unobserve() {}
  disconnect() {}
}

beforeEach(() => {
  vi.stubGlobal("ResizeObserver", FakeResizeObserver);
});

const bar = () => screen.getByRole("toolbar", { name: "Cue types" });
const chip = (name: string) => within(bar()).getByRole("button", { name });
const chipNames = () =>
  within(bar())
    .queryAllByRole("button")
    .filter((button) => button.dataset.typeId)
    .map((button) => button.getAttribute("aria-label"));
const cues = () => useDocument.getState().document.cues;
const solo = () => useCueSession.getState().solo;
const altClick = (element: HTMLElement) => fireEvent.click(element, { altKey: true });

test("shows one chip per shown type, with its drop key on the first ten", async () => {
  let doc = sampleProject(["/music/song.wav"]);
  await openApp(doc);
  expect(chipNames()).toEqual(["Lighting", "Sound", "Video", "Pyro", "Choreo", "Notes", "Standby"]);
  expect(chipNames().map((name) => chip(name ?? "").getAttribute("aria-keyshortcuts"))).toEqual([
    "1",
    "2",
    "3",
    "4",
    "5",
    "6",
    "7",
  ]);
  expect(chip("Lighting").textContent).toContain("1");

  for (const name of ["A", "B", "C", "D", "E"]) {
    let n = 0;
    doc = addCueType(doc, name, () => `${name}-${++n}`);
  }
  cleanup();
  await openApp(doc);
  act(() =>
    useDocument
      .getState()
      .setCueTypeShown(useDocument.getState().selectedTrackId, doc.cueTypes[2]?.id ?? "", false),
  );
  expect(chipNames()).not.toContain("Video");
  expect(chip("Sound").getAttribute("aria-keyshortcuts")).toBe("2");
  expect(chip("Pyro").getAttribute("aria-keyshortcuts")).toBe("3");
  expect(chip("C").getAttribute("aria-keyshortcuts")).toBe("9");
  expect(chip("D").getAttribute("aria-keyshortcuts")).toBe("0");
  expect(chip("E").hasAttribute("aria-keyshortcuts")).toBe(false);
});

test("the chips and their keys follow the track selected", async () => {
  const doc = sampleProject(["/music/a.wav", "/music/b.wav"]);
  const [first, second] = doc.tracks.map((track) => track.id);
  const sound = doc.cueTypes[1]?.id ?? "";
  await openApp({
    ...doc,
    tracks: doc.tracks.map((track) =>
      track.id === first ? { ...track, hiddenCueTypes: [sound] } : track,
    ),
  });
  act(() => useDocument.getState().selectTrack(first ?? ""));
  expect(chipNames()).not.toContain("Sound");
  expect(chip("Video").getAttribute("aria-keyshortcuts")).toBe("2");
  act(() => useDocument.getState().selectTrack(second ?? ""));
  expect(chipNames()).toContain("Sound");
  expect(chip("Video").getAttribute("aria-keyshortcuts")).toBe("3");
});

test("clicking a chip drops a cue", async () => {
  const doc = sampleProject(["/music/song.wav"]);
  const { user } = await openApp(doc);
  await user.click(chip("Sound"));
  expect(cues()).toHaveLength(1);
  expect(cues()[0]?.typeId).toBe(doc.cueTypes[1]?.id);
});

test("Alt-click solos a type, and again adds or removes one", async () => {
  const doc = sampleProject(["/music/song.wav"]);
  await openApp(doc);
  const [lighting, sound] = doc.cueTypes.map((type) => type.id);
  altClick(chip("Lighting"));
  expect(solo()).toEqual([lighting]);
  altClick(chip("Sound"));
  expect(solo()).toEqual([lighting, sound]);
  expect(chip("Sound").getAttribute("aria-pressed")).toBe("true");
  altClick(chip("Lighting"));
  expect(solo()).toEqual([sound]);
  altClick(chip("Sound"));
  expect(solo()).toBeNull();
  expect(cues()).toHaveLength(0);
});

test("in solo the other chips are dimmed and do nothing", async () => {
  const doc = sampleProject(["/music/song.wav"]);
  const { user } = await openApp(doc);
  altClick(chip("Pyro"));
  expect(chip("Lighting").dataset.dimmed).toBe("true");
  expect(chip("Pyro").dataset.dimmed).toBeUndefined();
  await user.click(chip("Lighting"));
  expect(cues()).toHaveLength(0);
  await user.click(chip("Pyro"));
  expect(cues()).toHaveLength(1);
});

test("S leaves solo; Alt-click on S clears the choice and stays in solo", async () => {
  const { user } = await openApp(sampleProject(["/music/song.wav"]));
  expect(within(bar()).queryByRole("button", { name: "Leave solo" })).toBeNull();
  altClick(chip("Video"));
  altClick(within(bar()).getByRole("button", { name: "Leave solo" }));
  expect(solo()).toEqual([]);
  expect(chip("Video").dataset.dimmed).toBe("true");
  await user.click(within(bar()).getByRole("button", { name: "Leave solo" }));
  expect(solo()).toBeNull();
  expect(chip("Video").dataset.dimmed).toBeUndefined();
});

test("solo ends when the track changes or the cue types dialog opens", async () => {
  const doc = sampleProject(["/music/a.wav", "/music/b.wav"]);
  const { user } = await openApp(doc);
  altClick(chip("Lighting"));
  act(() => useDocument.getState().selectTrack(doc.tracks[1]?.id ?? null));
  expect(solo()).toBeNull();
  altClick(chip("Lighting"));
  await user.click(within(bar()).getByRole("button", { name: "Cue type menu" }));
  await user.click(screen.getByRole("menuitem", { name: "Edit Cue Types…" }));
  expect(screen.getByRole("dialog", { name: "Cue Types" })).toBeTruthy();
  expect(solo()).toBeNull();
});

test("a locked chip shows a lock and drops nothing", async () => {
  const doc = sampleProject(["/music/song.wav"]);
  const { user } = await openApp(doc);
  act(() => useDocument.getState().setCueTypeLocked(doc.cueTypes[0]?.id ?? "", true));
  expect(chip("Lighting").getAttribute("aria-description")).toBe("Locked");
  expect(chip("Lighting").querySelector("svg")).not.toBeNull();
  expect(chip("Sound").querySelector("svg")).toBeNull();
  await user.click(chip("Lighting"));
  expect(cues()).toHaveLength(0);
});

test("the key shown on a chip follows the binding", async () => {
  const doc = sampleProject(["/music/song.wav"]);
  await openApp(doc);
  const keyOf = (name: string) =>
    within(chip(name)).queryByText(/./, { selector: "kbd" })?.textContent;
  expect(keyOf("Lighting")).toBe("1");
  expect(keyOf("Sound")).toBe("2");
  await act(() =>
    updateSection("shortcuts", {
      bindings: { dropCue1: "Q", dropCue2: null, dropCue3: "Shift+W" },
    }),
  );
  expect(keyOf("Lighting")).toBe("Q");
  expect(chip("Lighting").getAttribute("aria-keyshortcuts")).toBe("Q");
  // A slot with no key shows no key at all, not the old one.
  expect(keyOf("Sound")).toBeUndefined();
  expect(chip("Sound").getAttribute("aria-keyshortcuts")).toBeNull();
  expect(keyOf("Video")).toBe("Shift+W");
  await act(() => updateSection("shortcuts", { bindings: {} }));
  expect(keyOf("Sound")).toBe("2");
});
