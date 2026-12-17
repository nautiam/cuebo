import { act, screen, waitFor, within } from "@testing-library/react";
import type { UserEvent } from "@testing-library/user-event";
import { beforeEach, expect, test, vi } from "vitest";
import { MemoryBackend } from "../backend/memory";
import type { LtcChannelReport, LtcReport } from "../backend/port";
import { useDocument } from "../document/store";
import { useSession } from "../project/session";
import { resetShowMode, setShowMode } from "../show/showMode";
import { openApp, sampleProject } from "../test/app";
import { cueOf } from "../test/cues";
import { useUi } from "./ui";

class FakeResizeObserver {
  observe() {}
  unobserve() {}
  disconnect() {}
}

beforeEach(() => {
  vi.stubGlobal("ResizeObserver", FakeResizeObserver);
  resetShowMode();
});

const found = (over: Partial<LtcChannelReport> = {}): LtcChannelReport => ({
  channel: 1,
  rate: "25",
  measuredFps: 25,
  dropFrame: false,
  frames: 750,
  truncated: false,
  runs: [{ startSample: 0, timecode: "01:00:00:00", frames: 750 }],
  suggestion: { offsetFrames: 90_000, phaseSamples: 0, consistent: true, jumps: [] },
  ...over,
});
const report = (...channels: LtcChannelReport[]): LtcReport => ({
  sampleRate: 48_000,
  channels: 2,
  complete: true,
  found: channels,
});

const store = () => useDocument.getState();
const tracks = () => store().document.tracks;
const steps = () => store().history.past.length;

async function project(paths: string[] = ["/m/a.wav"]) {
  const backend = new MemoryBackend();
  const doc = sampleProject(paths);
  doc.cues = [cueOf(doc, "c1", 30)];
  const app = await openApp(doc, backend);
  return { ...app, backend };
}

const dropped = (backend: MemoryBackend, files: string[]) => act(() => backend.dropFiles(files));
const asking = () =>
  screen.queryByRole("dialog", { name: "Does this media have LTC recorded in it?" });
const ltcDialog = () => screen.queryByRole("dialog", { name: "Timecode in the file" });

test("adding files asks one question for the whole drop, and No LTC is the default", async () => {
  const { backend, user } = await project();
  const before = tracks().length;
  dropped(backend, ["/m/two.wav", "/m/one.wav", "/m/notes.txt"]);
  expect(asking()).toBeTruthy();
  // Nothing is added until the question is answered.
  expect(tracks()).toHaveLength(before);
  const no = within(asking() as HTMLElement).getByRole("button", { name: "No LTC" });
  expect(document.activeElement).toBe(no);
  const stepsBefore = steps();
  await user.keyboard("{Enter}");
  await waitFor(() => expect(tracks()).toHaveLength(before + 2));
  expect(
    tracks()
      .slice(-2)
      .map((track) => track.name),
  ).toEqual(["one", "two"]);
  expect(steps()).toBe(stepsBefore + 1);
  expect(asking()).toBeNull();
  expect(ltcDialog()).toBeNull();
});

test("Escape on the question means No LTC", async () => {
  const { backend, user } = await project();
  dropped(backend, ["/m/x.wav"]);
  await user.keyboard("{Escape}");
  await waitFor(() => expect(tracks().map((track) => track.name)).toContain("x"));
  expect(ltcDialog()).toBeNull();
});

test("Has LTC adds the tracks as one step and opens the dialog for exactly them", async () => {
  const { backend, user } = await project();
  backend.seedLtcReport("/m/x.wav", report(found()));
  const stepsBefore = steps();
  dropped(backend, ["/m/x.wav", "/m/y.wav"]);
  await user.click(within(asking() as HTMLElement).getByRole("button", { name: "Has LTC" }));
  await waitFor(() => expect(ltcDialog()).toBeTruthy());
  expect(steps()).toBe(stepsBefore + 1);
  const dialog = within(ltcDialog() as HTMLElement);
  expect(dialog.getAllByRole("checkbox", { name: /^Use for / })).toHaveLength(2);
  expect(dialog.getByText("x")).toBeTruthy();
  expect(dialog.getByText("y")).toBeTruthy();
  expect(dialog.queryByText("a")).toBeNull();
});

test("a drop with no audio file asks nothing", async () => {
  const { backend } = await project();
  dropped(backend, ["/m/notes.txt"]);
  expect(asking()).toBeNull();
  expect(useSession.getState().notice).toMatchObject({ kind: "skipped", count: 1 });
});

test("nothing is asked in Show Mode", async () => {
  const { backend } = await project();
  await act(() => setShowMode(true));
  dropped(backend, ["/m/x.wav"]);
  expect(asking()).toBeNull();
});

async function openRows(
  reports: Record<string, LtcReport>,
  paths = Object.keys(reports),
  more: (backend: MemoryBackend) => void = () => {},
) {
  const app = await project(paths);
  for (const [path, one] of Object.entries(reports)) app.backend.seedLtcReport(path, one);
  more(app.backend);
  act(() => useUi.setState({ ltcDialog: { trackIds: tracks().map((track) => track.id) } }));
  await screen.findByRole("dialog", { name: "Timecode in the file" });
  return { ...app, dialog: within(ltcDialog() as HTMLElement) };
}

test("a row is ticked only for one locked channel with a known rate and a steady timecode", async () => {
  const { dialog } = await openRows({
    "/m/a.wav": report(found()),
    "/m/b.wav": report(),
    "/m/c.wav": report(found({ rate: null, measuredFps: 23.976, suggestion: null })),
    "/m/d.wav": report(
      found({
        suggestion: { offsetFrames: 1, phaseSamples: 0, consistent: false, jumps: [96_000] },
      }),
    ),
    "/m/e.wav": report(found({ channel: 0 }), found({ channel: 1 })),
  });
  const box = (name: string) =>
    dialog.getByRole("checkbox", { name: `Use for ${name}` }) as HTMLInputElement;
  await waitFor(() => expect(box("a").checked).toBe(true));
  expect(dialog.getByText("Channel 2: 01:00:00:00 at the start of the file, 25 fps")).toBeTruthy();
  expect(box("b").checked).toBe(false);
  expect(box("b").disabled).toBe(true);
  expect(dialog.getByText("No LTC found")).toBeTruthy();
  expect(box("c").checked).toBe(false);
  expect(box("d").checked).toBe(false);
  expect(box("e").checked).toBe(false);
});

test("a row gives the timecode at the start of the file, not the first frame read", async () => {
  // LTC from sample 0 is first read on its second frame.
  const { dialog } = await openRows({
    "/m/a.wav": report(
      found({ runs: [{ startSample: 1920, timecode: "01:00:00:01", frames: 749 }] }),
    ),
    "/m/b.wav": report(found({ rate: null, measuredFps: 23.976, suggestion: null })),
  });
  expect(
    await dialog.findByText("Channel 2: 01:00:00:00 at the start of the file, 25 fps"),
  ).toBeTruthy();
  expect(dialog.queryByText(/01:00:00:01/)).toBeNull();
  expect(dialog.getByText("Channel 2: 23.976 fps")).toBeTruthy();
});

test("Apply sets rate, offset and channel of every ticked row as one undo step", async () => {
  const { dialog, user } = await openRows({
    "/m/a.wav": report(found()),
    "/m/b.wav": report(
      found({
        channel: 0,
        rate: "30",
        measuredFps: 30,
        suggestion: { offsetFrames: 216_000, phaseSamples: 0, consistent: true, jumps: [] },
      }),
    ),
  });
  await waitFor(() =>
    expect((dialog.getByRole("checkbox", { name: "Use for a" }) as HTMLInputElement).checked).toBe(
      true,
    ),
  );
  const before = structuredClone(store().document);
  const stepsBefore = steps();
  await user.click(dialog.getByRole("button", { name: "Apply" }));
  const [a, b] = tracks();
  expect(a).toMatchObject({ frameRate: "25", offsetFrames: 90_000, ltcChannels: [1] });
  expect(b).toMatchObject({ frameRate: "30", offsetFrames: 216_000, ltcChannels: [0] });
  // The cue stays at the same moment of the music: 30 frames at 30 fps are 25 at 25 fps.
  expect(store().document.cues[0]?.frame).toBe(25);
  expect(steps()).toBe(stepsBefore + 1);
  expect(ltcDialog()).toBeNull();
  act(() => store().undo());
  expect(store().document).toEqual(before);
});

test("an unticked row is left alone, and taking the channel out can be turned off", async () => {
  const { dialog, user } = await openRows({ "/m/a.wav": report(found()) });
  await waitFor(() =>
    expect((dialog.getByRole("checkbox", { name: "Use for a" }) as HTMLInputElement).checked).toBe(
      true,
    ),
  );
  await user.click(
    dialog.getByRole("checkbox", {
      name: "Take the LTC channel out of the music and the waveform",
    }),
  );
  await user.click(dialog.getByRole("button", { name: "Apply" }));
  expect(tracks()[0]).toMatchObject({ frameRate: "25", offsetFrames: 90_000, ltcChannels: [] });
});

test("a rate Cuebo does not offer changes neither rate nor offset, and only sets the channel aside", async () => {
  const { dialog, user } = await openRows({
    "/m/a.wav": report(found({ rate: null, measuredFps: 23.976, suggestion: null })),
  });
  expect(await dialog.findByText(/23\.976 fps is not a frame rate Cuebo offers/)).toBeTruthy();
  const before = tracks()[0];
  await user.click(dialog.getByRole("checkbox", { name: "Use for a" }));
  await user.click(dialog.getByRole("button", { name: "Apply" }));
  expect(tracks()[0]).toMatchObject({
    frameRate: before?.frameRate,
    offsetFrames: before?.offsetFrames,
    ltcChannels: [1],
  });
});

test("the dialog warns of a jump, of drop-outs, of an off-grid phase and of a file that is all LTC", async () => {
  const { dialog } = await openRows({
    "/m/a.wav": report(
      found({
        suggestion: {
          offsetFrames: 90_000,
          phaseSamples: 0,
          consistent: false,
          jumps: [5 * 48_000 + 100],
        },
      }),
    ),
    "/m/b.wav": report(
      found({
        runs: [
          { startSample: 0, timecode: "01:00:00:00", frames: 100 },
          { startSample: 200_000, timecode: "01:00:04:00", frames: 100 },
        ],
      }),
    ),
    "/m/c.wav": report(
      found({
        suggestion: { offsetFrames: 90_000, phaseSamples: 480, consistent: true, jumps: [] },
      }),
    ),
    "/m/d.wav": { ...report(found({ channel: 0 })), channels: 1 },
  });
  expect(await dialog.findByText(/jumps at 0:05/)).toBeTruthy();
  expect(dialog.getByText(/drops out and comes back in place/)).toBeTruthy();
  expect(dialog.getByText(/10 ms off/)).toBeTruthy();
  expect(dialog.getByText(/Every channel is LTC: the music will be silent/)).toBeTruthy();
});

test("asking again while the dialog is open reads the new tracks", async () => {
  const { backend } = await project(["/m/a.wav", "/m/b.wav"]);
  backend.seedLtcReport("/m/a.wav", report(found()));
  backend.seedLtcReport("/m/b.wav", report(found()));
  const [first, second] = tracks();
  act(() => useUi.setState({ ltcDialog: { trackIds: [first?.id ?? ""] } }));
  await screen.findByRole("dialog", { name: "Timecode in the file" });
  // Looked up each time: the dialog may be drawn anew.
  const dialog = () => within(ltcDialog() as HTMLElement);
  const box = (name: string) =>
    dialog().queryByRole("checkbox", { name: `Use for ${name}` }) as HTMLInputElement | null;
  await waitFor(() => expect(box("a")?.checked).toBe(true));
  act(() => useUi.setState({ ltcDialog: { trackIds: [second?.id ?? ""] } }));
  await waitFor(() => expect(box("b")?.checked).toBe(true));
  expect(dialog().queryByText(/Reading/)).toBeNull();
});

test("two files are read at a time, and closing the dialog stops the reading", async () => {
  const { backend, user } = await project(["/m/a.wav", "/m/b.wav", "/m/c.wav"]);
  const reading: { path: string; signal?: AbortSignal; finish: (report: LtcReport) => void }[] = [];
  vi.spyOn(backend, "scanLtc").mockImplementation(
    (path, signal) =>
      new Promise<LtcReport>((resolve) => {
        reading.push({ path, signal, finish: resolve });
      }),
  );
  act(() => useUi.setState({ ltcDialog: { trackIds: tracks().map((track) => track.id) } }));
  const dialog = within(await screen.findByRole("dialog", { name: "Timecode in the file" }));
  expect(dialog.getAllByText(/Reading/)).toHaveLength(3);
  expect(reading.map((one) => one.path)).toEqual(["/m/a.wav", "/m/b.wav"]);
  await act(async () => reading[0]?.finish(report(found())));
  await waitFor(() => expect(reading).toHaveLength(3));
  expect(reading[2]?.path).toBe("/m/c.wav");
  await user.click(dialog.getByRole("button", { name: "Cancel" }));
  expect(reading.slice(1).map((one) => one.signal?.aborted)).toEqual([true, true]);
});

test("a rate Cuebo does not offer with the channel kept says Apply leaves the file alone", async () => {
  const { dialog, user } = await openRows({
    "/m/a.wav": report(found({ rate: null, measuredFps: 23.976, suggestion: null })),
  });
  await dialog.findByText(/23\.976 fps is not a frame rate Cuebo offers/);
  const nothing = /Apply changes nothing for this file/;
  expect(dialog.queryByText(nothing)).toBeNull();
  await user.click(dialog.getByRole("checkbox", { name: "Use for a" }));
  await user.click(
    dialog.getByRole("checkbox", {
      name: "Take the LTC channel out of the music and the waveform",
    }),
  );
  expect(dialog.getByText(nothing)).toBeTruthy();
  expect((dialog.getByRole("button", { name: "Apply" }) as HTMLButtonElement).disabled).toBe(true);
});

test("a result that arrives after the dialog was closed changes nothing", async () => {
  const { backend, user } = await project();
  let finish: (report: LtcReport) => void = () => {};
  vi.spyOn(backend, "scanLtc").mockImplementation(
    () =>
      new Promise<LtcReport>((resolve) => {
        finish = resolve;
      }),
  );
  act(() => useUi.setState({ ltcDialog: { trackIds: tracks().map((track) => track.id) } }));
  const dialog = within(await screen.findByRole("dialog", { name: "Timecode in the file" }));
  expect(dialog.getByText(/Reading/)).toBeTruthy();
  await user.click(dialog.getByRole("button", { name: "Cancel" }));
  const before = structuredClone(store().document);
  await act(async () => finish(report(found())));
  expect(ltcDialog()).toBeNull();
  expect(store().document).toEqual(before);
});

test("a track deleted while it is read is left out when applying", async () => {
  const { backend, user } = await project(["/m/a.wav", "/m/b.wav"]);
  const resolvers: Record<string, (report: LtcReport) => void> = {};
  vi.spyOn(backend, "scanLtc").mockImplementation(
    (path) =>
      new Promise<LtcReport>((resolve) => {
        resolvers[path] = resolve;
      }),
  );
  const [first, second] = tracks();
  act(() => useUi.setState({ ltcDialog: { trackIds: tracks().map((track) => track.id) } }));
  const dialog = within(await screen.findByRole("dialog", { name: "Timecode in the file" }));
  act(() => store().removeTrack(first?.id ?? ""));
  await act(async () => {
    resolvers["/m/a.wav"]?.(report(found()));
    resolvers["/m/b.wav"]?.(report(found()));
  });
  await waitFor(() =>
    expect((dialog.getByRole("checkbox", { name: "Use for b" }) as HTMLInputElement).checked).toBe(
      true,
    ),
  );
  expect(dialog.queryByRole("checkbox", { name: "Use for a" })).toBeNull();
  await user.click(dialog.getByRole("button", { name: "Apply" }));
  expect(tracks()).toHaveLength(1);
  expect(tracks()[0]).toMatchObject({ id: second?.id, ltcChannels: [1] });
});

test("the track details say so when the file has LTC the question did not catch", async () => {
  const backend = new MemoryBackend();
  backend.seedLtcHint("/m/a.wav", { channel: 1, frame: 90_000, rate: "25", measuredFps: 25 });
  const doc = sampleProject(["/m/a.wav"]);
  const { user } = await openApp(doc, backend);
  const line = await screen.findByText("Channel 2 has LTC: 01:00:00:00, 25 fps");
  expect(line).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Use this timecode…" }));
  await screen.findByRole("dialog", { name: "Timecode in the file" });
});

test("the line is not shown in Show Mode, or once the channel is set aside", async () => {
  const backend = new MemoryBackend();
  backend.seedLtcHint("/m/a.wav", { channel: 1, frame: 90_000, rate: "25", measuredFps: 25 });
  await openApp(sampleProject(["/m/a.wav"]), backend);
  await screen.findByText(/Channel 2 has LTC/);
  await act(() => setShowMode(true));
  expect(screen.queryByText(/Channel 2 has LTC/)).toBeNull();
  await act(() => setShowMode(false));
  await screen.findByText(/Channel 2 has LTC/);
  act(() => store().setTrackLtcChannels(tracks()[0]?.id ?? "", [1]));
  await waitFor(() => expect(screen.queryByText(/Channel 2 has LTC/)).toBeNull());
});

test("the track dialog shows the channel, reads LTC again and gives the channel back to the music", async () => {
  const backend = new MemoryBackend();
  const doc = sampleProject(["/m/a.wav"]);
  const [track] = doc.tracks;
  if (track) track.ltcChannels = [1];
  const { user } = await openApp(doc, backend);
  act(() => useUi.setState({ trackDialog: { kind: "edit", trackId: track?.id ?? "" } }));
  const edit = within(await screen.findByRole("dialog", { name: "Edit Track" }));
  expect(edit.getByText("Channel 2")).toBeTruthy();
  await user.click(edit.getByRole("button", { name: "Use this channel as music again" }));
  expect(tracks()[0]?.ltcChannels).toEqual([]);
  expect(edit.getByText("None")).toBeTruthy();
  await user.click(edit.getByRole("button", { name: "Read LTC…" }));
  await screen.findByRole("dialog", { name: "Timecode in the file" });
  expect(screen.queryByRole("dialog", { name: "Edit Track" })).toBeNull();
});

async function newTrackDialog(backend: MemoryBackend, user: UserEvent, file: string | null) {
  act(() => useUi.setState({ trackDialog: { kind: "new" } }));
  const dialog = within(await screen.findByRole("dialog", { name: "New Track" }));
  if (file) {
    backend.queuePick(file);
    await user.click(dialog.getByRole("button", { name: "Choose File…" }));
    await dialog.findByText(file.split("/").pop() ?? "");
  }
  return dialog;
}

test("New Track: Has LTC saves the track in one step, then opens the LTC dialog on it", async () => {
  const { backend, user } = await project();
  backend.seedLtcReport("/m/new.wav", report(found()));
  const dialog = await newTrackDialog(backend, user, "/m/new.wav");
  const no = dialog.getByRole("radio", { name: "No LTC" }) as HTMLInputElement;
  expect(no.checked).toBe(true);
  await user.click(dialog.getByRole("radio", { name: "Has LTC" }));
  const stepsBefore = steps();
  await user.click(dialog.getByRole("button", { name: "Add Track" }));
  const added = tracks().at(-1);
  expect(added?.media.main?.absolutePath).toBe("/m/new.wav");
  expect(steps()).toBe(stepsBefore + 1);
  await screen.findByRole("dialog", { name: "Timecode in the file" });
  expect(useUi.getState().ltcDialog?.trackIds).toEqual([added?.id]);
});

test("New Track: No LTC does not open the LTC dialog", async () => {
  const { backend, user } = await project();
  const dialog = await newTrackDialog(backend, user, "/m/new.wav");
  await user.click(dialog.getByRole("button", { name: "Add Track" }));
  expect(tracks().at(-1)?.media.main?.absolutePath).toBe("/m/new.wav");
  expect(ltcDialog()).toBeNull();
  expect(useUi.getState().ltcDialog).toBeNull();
});

test("New Track without a file has no LTC choice, and neither has an existing track", async () => {
  const { backend, user } = await project();
  const dialog = await newTrackDialog(backend, user, null);
  expect(dialog.queryByRole("radio", { name: "Has LTC" })).toBeNull();
  act(() => useUi.setState({ trackDialog: null }));
  act(() => useUi.setState({ trackDialog: { kind: "edit", trackId: tracks()[0]?.id ?? "" } }));
  const edit = within(await screen.findByRole("dialog", { name: "Edit Track" }));
  expect(edit.queryByRole("radio", { name: "Has LTC" })).toBeNull();
});

test("a second drop while the question is open joins it, sorted by name without repeats", async () => {
  const { backend, user } = await project();
  const before = tracks().length;
  dropped(backend, ["/m/d.wav", "/m/b.wav"]);
  dropped(backend, ["/m/c.wav", "/m/a2.wav", "/m/b.wav"]);
  expect(useUi.getState().ltcAsk?.paths).toEqual(["/m/a2.wav", "/m/b.wav", "/m/c.wav", "/m/d.wav"]);
  await user.keyboard("{Enter}");
  await waitFor(() => expect(tracks()).toHaveLength(before + 4));
  expect(
    tracks()
      .slice(-4)
      .map((track) => track.name),
  ).toEqual(["a2", "b", "c", "d"]);
});
