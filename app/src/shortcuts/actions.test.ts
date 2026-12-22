import { act } from "@testing-library/react";
import { beforeEach, expect, test } from "vitest";
import { MemoryBackend } from "../backend/memory";
import type { Cue, ProjectDocument } from "../backend/port";
import { endEdit, useCueSession } from "../cues/session";
import { useDocument } from "../document/store";
import { useUi } from "../panels/ui";
import { useSession } from "../project/session";
import type { Services } from "../services";
import { updateSection, useSettings } from "../settings/store";
import { resetShowMode, setShowMode, useShowMode } from "../show/showMode";
import { cueOf, openTrack, songProject } from "../test/cues";
import { createMockTransport } from "../transport/mock";
import { runAction } from "./actions";
import type { Action } from "./keymap";

const transport = createMockTransport(() => 0);
const backend = new MemoryBackend();
const reach = { transport, lifecycle: {} as Services["lifecycle"], backend };
const SAMPLES_PER_FRAME = 1600; // 48 kHz at 30 fps

const run = (action: Action) => act(() => runAction(action, reach));
const seekFrame = (frame: number, perFrame = SAMPLES_PER_FRAME) => transport.seek(frame * perFrame);
const playheadFrame = (perFrame = SAMPLES_PER_FRAME) =>
  Math.floor(transport.getState().positionSamples / perFrame);
const store = () => useDocument.getState();
const frameOf = (id: string) => store().document.cues.find((cue) => cue.id === id)?.frame;
const editing = () => useCueSession.getState().editing;

async function open(build: (doc: ProjectDocument) => Cue[], tracks = 1) {
  const base = songProject(tracks);
  const doc = { ...base, cues: build(base) };
  await openTrack(doc, transport);
  return doc;
}

function lock(doc: ProjectDocument, type: number) {
  act(() => store().setCueTypeLocked(doc.cueTypes[type]?.id ?? "", true));
}

beforeEach(() => {
  resetShowMode();
  transport.load(null);
});

test("Down and Up go to the next and previous cue and select it", async () => {
  await open((doc) => [cueOf(doc, "a", 30), cueOf(doc, "b", 60), cueOf(doc, "c", 90)]);
  seekFrame(60);
  run("nextCue");
  expect(playheadFrame()).toBe(90);
  expect(store().selectedCueIds).toEqual(["c"]);
  seekFrame(60);
  run("previousCue");
  expect(playheadFrame()).toBe(30);
  expect(store().selectedCueIds).toEqual(["a"]);
});

test("S brings the earliest selected cue to the playhead and keeps the spacing", async () => {
  await open((doc) => [cueOf(doc, "a", 30), cueOf(doc, "b", 50)]);
  act(() => store().selectCues(["b", "a"]));
  seekFrame(100);
  run("snapCuesToPlayhead");
  expect([frameOf("a"), frameOf("b")]).toEqual([100, 120]);
});

test("S and the arrows work on a selection of two hundred thousand cues", async () => {
  await open((doc) =>
    Array.from({ length: 200_000 }, (_, i) => cueOf(doc, `c${i}`, 1000 + (i % 700), 0)),
  );
  act(() => store().selectCues(store().document.cues.map((cue) => cue.id)));
  expect(store().selectedCueIds).toHaveLength(200_000);
  seekFrame(5);
  run("snapCuesToPlayhead");
  expect([frameOf("c0"), frameOf("c699"), frameOf("c700")]).toEqual([5, 704, 5]);
  run("nudgeCuesForwardSmall");
  expect([frameOf("c0"), frameOf("c699")]).toEqual([6, 705]);
}, 60000);

test("Alt+arrow moves the playhead and the selected cues by the same step", async () => {
  await open((doc) => [cueOf(doc, "a", 30)]);
  act(() => store().selectCues(["a"]));
  seekFrame(60);
  run("nudgeCuesForwardMedium");
  expect([frameOf("a"), playheadFrame()]).toEqual([40, 70]);
  run("nudgeCuesBackSmall");
  expect([frameOf("a"), playheadFrame()]).toEqual([39, 69]);
});

test("Alt+arrow stops where a follow-on cue reaches the end of the track", async () => {
  // 60 s at 30 fps ends at frame 1799; b follows a 3 s (90 frames) later.
  await open((doc) => [cueOf(doc, "a", 1700), cueOf(doc, "b", 1790)]);
  act(() => store().setCueTrigger(["b"], "withPrevious"));
  act(() => store().selectCues(["a"]));
  seekFrame(1700);
  run("nudgeCuesForwardMedium");
  expect([frameOf("a"), frameOf("b"), playheadFrame()]).toEqual([1709, 1799, 1709]);
});

test("the step sizes come from the settings", async () => {
  const base = songProject();
  const doc = {
    ...base,
    tracks: base.tracks.map((track) => ({ ...track, frameRate: "25" as const })),
  };
  await openTrack(doc, transport);
  await act(() =>
    updateSection("shortcuts", {
      nudge: {
        small: { amount: 2, unit: "frames" },
        medium: { amount: 10, unit: "frames" },
        large: { amount: 3, unit: "seconds" },
      },
    }),
  );
  const perFrame = 48000 / 25;
  seekFrame(0, perFrame);
  run("nudgeForwardSmall");
  expect(playheadFrame(perFrame)).toBe(2);
  run("nudgeForwardLarge");
  expect(playheadFrame(perFrame)).toBe(77);
});

test("number keys drop on the first ten shown types", async () => {
  const doc = await open(() => []);
  act(() => {
    for (const name of ["Eight", "Nine", "Ten", "Eleven"]) store().addCueType(name);
    store().setCueTypeShown(store().selectedTrackId, doc.cueTypes[0]?.id ?? "", false);
  });
  const types = store().document.cueTypes;
  seekFrame(30);
  run("dropCue1");
  run("dropCue10");
  const dropped = store().document.cues.map((cue) => cue.typeId);
  expect(dropped).toEqual([types[1]?.id, types[10]?.id]);
});

test("number keys follow the types shown on the selected track", async () => {
  const doc = await open(() => [], 2);
  const [first, second] = doc.tracks.map((track) => track.id);
  const types = doc.cueTypes.map((type) => type.id);
  act(() => {
    store().selectTrack(first ?? "");
    store().setCueTypeShown(first ?? "", types[0] ?? "", false);
  });
  seekFrame(30);
  run("dropCue1");
  act(() => store().selectTrack(second ?? ""));
  seekFrame(30);
  run("dropCue1");
  const dropped = store().document.cues.map((cue) => [cue.trackId, cue.typeId]);
  expect(dropped).toEqual([
    [first, types[1]],
    [second, types[0]],
  ]);
});

test("Delete removes the selected cues, except locked ones", async () => {
  const doc = await open((doc) => [cueOf(doc, "a", 30, 0), cueOf(doc, "b", 40, 1)]);
  lock(doc, 1);
  act(() => store().selectCues(["a", "b"]));
  run("deleteCues");
  expect(store().document.cues.map((cue) => cue.id)).toEqual(["b"]);
});

test("Mod+A selects every listed cue of the track, not hidden ones", async () => {
  const doc = await open(
    (doc) => [
      cueOf(doc, "a", 30, 0),
      cueOf(doc, "b", 40, 1),
      cueOf(doc, "hidden", 50, 2),
      cueOf(doc, "elsewhere", 60, 0, {}, 1),
    ],
    2,
  );
  act(() => store().setCueTypeShown(store().selectedTrackId, doc.cueTypes[2]?.id ?? "", false));
  run("selectAllCues");
  expect(store().selectedCueIds).toEqual(["a", "b"]);
});

test("L and F open the label and fade of the active cue", async () => {
  const doc = await open((doc) => [cueOf(doc, "a", 30, 0), cueOf(doc, "b", 60, 1)]);
  seekFrame(45);
  run("labelCue");
  expect(editing()).toEqual({ cueId: "a", cell: "label" });
  act(() => endEdit(reach));
  act(() => store().selectCues(["b"]));
  run("fadeCue");
  expect(editing()).toEqual({ cueId: "b", cell: "fade" });
  act(() => endEdit(reach));
  lock(doc, 1);
  run("labelCue");
  expect(editing()).toBeNull();
});

test("F does nothing while the FADE column is hidden", async () => {
  await open((doc) => [cueOf(doc, "a", 30)]);
  const columns = useSettings.getState().settings.cues.columns;
  await act(() =>
    updateSection("cues", {
      columns: columns.map((column) => ({ ...column, shown: column.id !== "fade" })),
    }),
  );
  seekFrame(30);
  run("fadeCue");
  expect(editing()).toBeNull();
});

test("labelling pauses and resumes only when the setting says so", async () => {
  await open((doc) => [cueOf(doc, "a", 30)]);
  seekFrame(30);
  transport.play();
  run("labelCue");
  expect(transport.getState().status).toBe("playing");
  act(() => endEdit(reach));

  await act(() => updateSection("cues", { pauseWhileLabelling: true }));
  run("labelCue");
  expect(transport.getState().status).toBe("paused");
  act(() => endEdit(reach));
  expect(transport.getState().status).toBe("playing");

  transport.pause();
  run("labelCue");
  act(() => endEdit(reach));
  expect(transport.getState().status).toBe("paused");
});

test("a cue that leaves the list ends its edit and playback resumes", async () => {
  const doc = await open(
    (doc) => [cueOf(doc, "a", 30, 0), cueOf(doc, "b", 40, 1), cueOf(doc, "t2", 50, 0, {}, 1)],
    2,
  );
  await act(() => updateSection("cues", { pauseWhileLabelling: true }));
  seekFrame(30);
  transport.play();
  act(() => store().selectCues(["a"]));
  run("labelCue");
  expect(transport.getState().status).toBe("paused");
  act(() => useCueSession.setState({ solo: [doc.cueTypes[1]?.id ?? ""] }));
  expect(editing()).toBeNull();
  expect(transport.getState().status).toBe("playing");

  act(() => useCueSession.setState({ solo: null }));
  act(() => store().selectCues(["b"]));
  run("labelCue");
  act(() => store().selectTrack(doc.tracks[1]?.id ?? null));
  expect(editing()).toBeNull();
});

test("with label-on-create a dropped cue opens its label", async () => {
  await open(() => []);
  await act(() => updateSection("cues", { labelOnCreate: true }));
  seekFrame(30);
  run("dropCue1");
  const [cue] = store().document.cues;
  expect(editing()).toEqual({ cueId: cue?.id, cell: "label" });
});

test("the two label setting keys flip their settings", async () => {
  await open(() => []);
  const cues = () => useSettings.getState().settings.cues;
  run("toggleLabelOnCreate");
  expect(cues().labelOnCreate).toBe(true);
  expect(useSession.getState().notice).toMatchObject({ kind: "info" });
  run("toggleLabelOnCreate");
  expect(cues().labelOnCreate).toBe(false);
  run("togglePauseWhileLabelling");
  expect(cues().pauseWhileLabelling).toBe(true);
});

test("Mod+G opens Go to Cue and Mod+T flips the breakdown", async () => {
  await open(() => []);
  run("goToCue");
  expect(useUi.getState().goToCueOpen).toBe(true);
  run("toggleBreakdown");
  expect(useSettings.getState().settings.layout.breakdown).toBe(true);
});

test("drop cue keys do nothing in show mode", async () => {
  await open((doc) => [cueOf(doc, "a", 30, 0)]);
  seekFrame(30);
  const before = store().history;
  await act(() => setShowMode(true));
  for (const key of ["dropCue1", "dropCue2", "dropCue10"] as const) run(key);
  expect(store().history).toBe(before);
  expect(store().document.cues.map((cue) => cue.id)).toEqual(["a"]);
  expect(store().selectedCueIds).toEqual([]);
  expect(editing()).toBeNull();
});

test("label, fade, nudge cues, delete, paste and undo do nothing in show mode", async () => {
  await open((doc) => [cueOf(doc, "a", 30, 0), cueOf(doc, "b", 60, 0)]);
  act(() => store().selectCues(["a", "b"]));
  seekFrame(45);
  const before = store();
  await act(() => setShowMode(true));
  for (const action of [
    "labelCue",
    "fadeCue",
    "nudgeCuesForwardSmall",
    "nudgeCuesBackLarge",
    "snapCuesToPlayhead",
    "deleteCues",
    "undo",
    "redo",
    "newTrack",
    "editTrack",
    "importCues",
  ] as const) {
    run(action);
  }
  expect(store().history).toBe(before.history);
  expect(store().document).toBe(before.document);
  expect(editing()).toBeNull();
  // Not even the playhead moves with the cues.
  expect(playheadFrame()).toBe(45);
  expect(useUi.getState().trackDialog).toBeNull();
  expect(useUi.getState().importOpen).toBe(false);
});

test("transport and go-to keys still work in show mode", async () => {
  await open((doc) => [cueOf(doc, "a", 30), cueOf(doc, "b", 60), cueOf(doc, "c", 90)]);
  await act(() => setShowMode(true));
  seekFrame(60);
  run("nextCue");
  expect(playheadFrame()).toBe(90);
  run("previousCue");
  run("previousCue");
  expect(playheadFrame()).toBe(30);
  run("nudgeForwardSmall");
  expect(playheadFrame()).toBe(31);
  run("selectAllCues");
  expect(store().selectedCueIds).toHaveLength(3);
  run("goToCue");
  expect(useUi.getState().goToCueOpen).toBe(true);
  run("toTrackEnd");
  expect(playheadFrame()).toBeGreaterThan(90);
  run("toTrackStart");
  run("playPause");
  expect(["starting", "playing"]).toContain(transport.getState().status);
  run("playPause");
});

test("toggleShowMode turns show mode on and off", async () => {
  await open(() => []);
  run("toggleShowMode");
  await act(async () => {});
  expect(useShowMode.getState().on).toBe(true);
  run("toggleShowMode");
  await act(async () => {});
  expect(useShowMode.getState().on).toBe(false);
});

test("openLogFolder asks the shell for the folder, and says why when it cannot", async () => {
  await open(() => []);
  run("openLogFolder");
  await act(async () => {});
  expect(backend.logFolderOpens).toBe(1);
  const failing = new MemoryBackend();
  failing.openLogFolder = () => Promise.reject({ code: "io", message: "xdg-open: not found" });
  await act(() => runAction("openLogFolder", { ...reach, backend: failing }));
  await act(async () => {});
  expect(useSession.getState().notice).toEqual({
    kind: "info",
    key: "tools.logFolderFailed",
    values: { why: "xdg-open: not found" },
  });
});

test("Find cues opens the search; Select all then takes only the cues it shows", async () => {
  await open((doc) => [
    cueOf(doc, "a", 10, 0, { label: "Đạo cụ" }),
    cueOf(doc, "b", 20, 0, { label: "Pyro" }),
    cueOf(doc, "c", 30, 0, { note: "dao CU vào" }),
  ]);
  run("findCue");
  expect(useCueSession.getState().search).toBe("");
  act(() => useCueSession.setState({ search: "dao cu" }));
  run("selectAllCues");
  expect(store().selectedCueIds).toEqual(["a", "c"]);
  act(() => useCueSession.setState({ search: null }));
});
