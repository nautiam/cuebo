import { act, screen, waitFor, within } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { MemoryBackend } from "../backend/memory";
import type { BackendError, MediaAnalysis, Table } from "../backend/port";
import { useDocument } from "../document/store";
import { useSession } from "../project/session";
import { resetShowMode, setShowMode } from "../show/showMode";
import { openApp, sampleProject, startApp } from "../test/app";
import { useUi } from "./ui";

const FILE = "/in/cues.csv";

function silence(sampleRate: number, seconds: number): MediaAnalysis {
  const buckets = Math.ceil((sampleRate * seconds) / 256);
  return {
    sampleRate,
    channels: 2,
    frames: sampleRate * seconds,
    framesPerBucket: 256,
    min: new Float32Array(buckets),
    max: new Float32Array(buckets),
    ltcHint: null,
  };
}

const csv = (rows: string[][]): Table => ({ delimiter: "comma", rows });

async function open(
  table: Table | BackendError | null,
  tracks: (string | null)[] = ["/music/song.wav"],
) {
  const backend = new MemoryBackend();
  backend.seedMedia("/music/song.wav", silence(48000, 60));
  if (table) backend.seedTable(FILE, table);
  const app = await openApp(sampleProject(tracks), backend);
  if (tracks.length === 0) return app;
  await waitFor(() => expect(app.services.transport.getState().trackId).not.toBeNull());
  await screen.findByTestId("timeline-wave");
  return app;
}

async function start(
  app: Awaited<ReturnType<typeof open>>,
  how: "keys" | "menu" | "macOS" = "keys",
  file = FILE,
) {
  app.backend.queuePick(file);
  if (how === "keys") {
    await app.user.keyboard("{Control>}{Shift>}i{/Shift}{/Control}");
  } else if (how === "macOS") {
    act(() => app.backend.chooseMenuItem("importCues"));
  } else {
    await app.user.click(screen.getByRole("button", { name: "Project menu" }));
    await app.user.click(screen.getByRole("menuitem", { name: "Import Cues…" }));
  }
  return within(await screen.findByRole("dialog", { name: "Import Cues" }));
}

const cues = () => useDocument.getState().document.cues;
const status = (dialog: ReturnType<typeof within>) => dialog.getByRole("status").textContent ?? "";

const SAMPLE = csv([
  ["Time", "Cue", "Type", "Label", "Fade", "Note"],
  ["00:00:01:00", "1", "Lighting", "Open", "2", "first"],
  ["00:00:02:00", "2", "Sound", "Bang", "", ""],
  ["00:00:03:00", "", "", "Quiet", "+", ""],
  ["00:00:04:00", "", "", "", "", ""],
  ["00:00:05:00", "", "", "", "", ""],
  ["00:00:06:00", "", "", "", "", ""],
  ["00:00:07:00", "", "", "", "", ""],
  ["00:00:08:00", "", "", "", "", ""],
  ["00:00:09:00", "", "", "", "", ""],
  ["00:00:10:00", "", "", "", "", ""],
]);

test("Mod+Shift+I and the menu item open the import", async () => {
  const app = await open(SAMPLE);
  const first = await start(app, "keys");
  await app.user.click(first.getByRole("button", { name: "Cancel" }));
  expect(screen.queryByRole("dialog")).toBeNull();
  await start(app, "menu");
  expect(useUi.getState().importOpen).toBe(true);
});

test("File › Import Cues… in the macOS menu opens the import, but not over a dialog or in Show Mode", async () => {
  const app = await open(SAMPLE);
  const dialog = await start(app, "macOS");
  act(() => app.backend.chooseMenuItem("importCues"));
  expect(screen.getAllByRole("dialog")).toHaveLength(1);
  await app.user.click(dialog.getByRole("button", { name: "Cancel" }));
  await act(() => setShowMode(true));
  act(() => app.backend.chooseMenuItem("importCues"));
  expect(useUi.getState().importOpen).toBe(false);
  act(() => resetShowMode());
});

test("a cancelled file pick opens nothing", async () => {
  const app = await open(SAMPLE);
  app.backend.queuePick(null);
  await app.user.keyboard("{Control>}{Shift>}i{/Shift}{/Control}");
  await waitFor(() => expect(useUi.getState().importOpen).toBe(false));
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("without a selected track the command says to select one", async () => {
  const app = await open(SAMPLE, []);
  app.backend.queuePick(FILE);
  await app.user.keyboard("{Control>}{Shift>}i{/Shift}{/Control}");
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(useSession.getState().notice).toMatchObject({ kind: "info", key: "import.needTrack" });
  expect(screen.getByRole("status").textContent).toContain("Select a track to import cues into.");
});

test("shows the first rows, the guessed columns and the number of cues that will come in", async () => {
  const app = await open(SAMPLE);
  const dialog = await start(app);
  const table = dialog.getByRole("table", { name: "Preview of the first rows" });
  // The header row and seven data rows.
  expect(within(table).getAllByRole("row")).toHaveLength(1 + 8);
  expect(within(table).queryByText("00:00:09:00")).toBeNull();
  const use = (n: number) =>
    (dialog.getByRole("combobox", { name: `Column ${n}` }) as HTMLSelectElement).value;
  expect([1, 2, 3, 4, 5, 6].map(use)).toEqual(["time", "number", "type", "label", "fade", "note"]);
  expect(
    (dialog.getByRole("checkbox", { name: "The first row is a header" }) as HTMLInputElement)
      .checked,
  ).toBe(true);
  expect(status(dialog)).toBe("10 cues will be imported.");
});

test("changing a column or the header tick updates the count", async () => {
  const app = await open(SAMPLE);
  const dialog = await start(app);
  await app.user.click(dialog.getByRole("checkbox", { name: "The first row is a header" }));
  expect(status(dialog)).toContain("10 cues will be imported.");
  expect(status(dialog)).toContain("unreadable time: 1");
  await app.user.selectOptions(dialog.getByRole("combobox", { name: "Column 1" }), "unused");
  expect(status(dialog)).toContain("0 cues will be imported.");
  expect(dialog.getByRole("button", { name: "Import" }).hasAttribute("disabled")).toBe(true);
});

test("a field is on one column only: choosing it again moves it", async () => {
  const app = await open(SAMPLE);
  const dialog = await start(app);
  await app.user.selectOptions(dialog.getByRole("combobox", { name: "Column 5" }), "label");
  const use = (n: number) =>
    (dialog.getByRole("combobox", { name: `Column ${n}` }) as HTMLSelectElement).value;
  expect([use(4), use(5)]).toEqual(["unused", "label"]);
});

test("the time format can be switched to seconds", async () => {
  const app = await open(
    csv([
      ["Time", "Label"],
      ["1.5", "a"],
      ["2,5", "b"],
    ]),
  );
  const dialog = await start(app);
  expect(
    (dialog.getByRole("combobox", { name: "Time is written as" }) as HTMLSelectElement).value,
  ).toBe("seconds");
  await app.user.click(dialog.getByRole("button", { name: "Import" }));
  expect(cues().map((cue) => cue.frame)).toEqual([45, 75]);
});

test("Import adds the cues to the selected track and reports what was skipped and why", async () => {
  const app = await open(
    csv([
      ["Time", "Type", "Label"],
      ["00:00:01:00", "Lighting", "ok"],
      ["00:00:01:00", "lighting", "again"],
      ["00:00:02:00", "Lasers", "new type"],
      ["00:09:00:00", "Lighting", "past the end"],
      ["later", "Lighting", "no time"],
    ]),
  );
  const dialog = await start(app);
  await app.user.click(dialog.getByRole("button", { name: "Import" }));
  expect(screen.queryByRole("dialog")).toBeNull();
  const trackId = useDocument.getState().selectedTrackId;
  expect(cues().map((cue) => [cue.trackId, cue.frame, cue.label])).toEqual([
    [trackId, 30, "ok"],
    [trackId, 60, "new type"],
  ]);
  const types = useDocument.getState().document.cueTypes;
  expect(types.at(-1)?.name).toBe("Lasers");
  expect(useDocument.getState().selectedCueIds).toEqual(cues().map((cue) => cue.id));
  const notice = screen.getByRole("status").textContent ?? "";
  expect(notice).toContain("Imported 2 cues.");
  expect(notice).toContain("unreadable time: 1");
  expect(notice).toContain("outside the track: 1");
  expect(notice).toContain("same type and frame as another cue: 1");
});

test("the whole import is one undo step", async () => {
  const app = await open(
    csv([
      ["Time", "Type"],
      ["00:00:01:00", "Lasers"],
      ["00:00:02:00", "Lighting"],
    ]),
  );
  const before = useDocument.getState().document;
  const dialog = await start(app);
  await app.user.click(dialog.getByRole("button", { name: "Import" }));
  expect(cues()).toHaveLength(2);
  act(() => useDocument.getState().undo());
  expect(useDocument.getState().document).toBe(before);
});

test("rows of a locked type are left out and the notice says so", async () => {
  const app = await open(
    csv([
      ["Time", "Type"],
      ["00:00:01:00", "Sound"],
      ["00:00:02:00", "Lighting"],
    ]),
  );
  act(() => {
    const store = useDocument.getState();
    store.setCueTypeLocked(store.document.cueTypes[1]?.id ?? "", true);
  });
  const dialog = await start(app);
  expect(status(dialog)).toContain("locked type: 1");
  await app.user.click(dialog.getByRole("button", { name: "Import" }));
  expect(cues()).toHaveLength(1);
  expect(screen.getByRole("status").textContent).toContain("locked type: 1");
});

test("the type for rows without one cannot be a hidden or locked type", async () => {
  const app = await open(csv([["Time"], ["00:00:01:00"]]));
  act(() => {
    const store = useDocument.getState();
    const [lighting, sound, video] = store.document.cueTypes;
    store.setCueTypeShown(store.selectedTrackId, lighting?.id ?? "", false);
    store.setCueTypeLocked(sound?.id ?? "", true);
    expect(video).toBeDefined();
  });
  const dialog = await start(app);
  const select = dialog.getByRole("combobox", { name: "Cue type when the file gives none" });
  const names = within(select)
    .getAllByRole("option")
    .map((option) => option.textContent);
  expect(names).not.toContain("Lighting");
  expect(names).not.toContain("Sound");
  expect(names[0]).toBe("Video");
  await app.user.click(dialog.getByRole("button", { name: "Import" }));
  expect(cues().map((cue) => cue.typeId)).toEqual([
    useDocument.getState().document.cueTypes[2]?.id,
  ]);
});

test("with no type that can take cues, Import is off and says why", async () => {
  const app = await open(csv([["Time"], ["00:00:01:00"]]));
  act(() => {
    const store = useDocument.getState();
    for (const type of store.document.cueTypes)
      store.setCueTypeShown(store.selectedTrackId, type.id, false);
  });
  const dialog = await start(app);
  expect(dialog.getByText(/No cue type can take imported cues/)).toBeTruthy();
  expect(dialog.getByRole("button", { name: "Import" }).hasAttribute("disabled")).toBe(true);
});

test.each<[string, BackendError, string]>([
  [
    "too large",
    { code: "tooLarge", message: "9 MB" },
    "The file is too large: up to 8 MB and 50,000 rows.",
  ],
  ["not text", { code: "notText", message: "binary" }, "This file is not text."],
  ["unreadable", { code: "io", message: "denied" }, "The file could not be read or written."],
])("a file that cannot be read (%s) says why and changes nothing", async (_name, error, text) => {
  const app = await open(error);
  const before = useDocument.getState().document;
  const dialog = await start(app);
  const alert = await dialog.findByRole("alert");
  expect(alert.textContent).toContain(text);
  if (error.code === "io") expect(alert.textContent).toContain(error.message);
  expect(dialog.queryByRole("button", { name: "Import" })).toBeNull();
  await app.user.click(dialog.getByRole("button", { name: "Cancel" }));
  expect(useDocument.getState().document).toBe(before);
});

test("a file that had to be read as Latin-1 carries a warning that does not stop the import", async () => {
  const app = await open({
    ...csv([
      ["Time", "Label"],
      ["00:00:01:00", "caf\u00e9"],
    ]),
    legacyEncoding: true,
  });
  const dialog = await start(app);
  expect(dialog.getByText(/not UTF-8, so accented letters may be wrong/)).toBeTruthy();
  expect(status(dialog)).toBe("1 cue will be imported.");
  await app.user.click(dialog.getByRole("button", { name: "Import" }));
  expect(cues()).toHaveLength(1);
});

test.each([
  ["without the flag", csv([["Time"], ["00:00:01:00"]])],
  ["with the flag off", { ...csv([["Time"], ["00:00:01:00"]]), legacyEncoding: false }],
])("a file read as UTF-8 or UTF-16 has no encoding warning (%s)", async (_name, table) => {
  const app = await open(table);
  const dialog = await start(app);
  expect(dialog.queryByText(/not UTF-8/)).toBeNull();
});

test("the encoding warning is in Vietnamese when the language is", async () => {
  const backend = new MemoryBackend();
  backend.seedTable(FILE, { ...SAMPLE, legacyEncoding: true });
  backend.seedMedia("/music/song.wav", silence(48000, 60));
  const app = await startApp(backend, "vi");
  backend.seedProject("/shows/a.cuebo", sampleProject(["/music/song.wav"]));
  await act(() => app.services.lifecycle.openProject("/shows/a.cuebo"));
  backend.queuePick(FILE);
  await app.user.keyboard("{Control>}{Shift>}i{/Shift}{/Control}");
  const dialog = within(await screen.findByRole("dialog", { name: "Nhập cue" }));
  expect(dialog.getByText(/không phải UTF-8/)).toBeTruthy();
});

test("a table of 500 columns shows 64 and says only those are used", async () => {
  const wide = Array.from({ length: 500 }, (_, i) => (i === 0 ? "00:00:01:00" : `c${i}`));
  const app = await open(csv([wide, ["00:00:02:00", "x"]]));
  const dialog = await start(app);
  const columns = dialog.getAllByRole("combobox", { name: /^Column \d+$/ });
  expect(columns).toHaveLength(64);
  expect(columns.at(-1)?.getAttribute("aria-label")).toBe("Column 64");
  expect(dialog.getByText("Only the first 64 columns are used.")).toBeTruthy();
  expect(status(dialog)).toBe("2 cues will be imported.");
});

test.each([7, 64])("a table of %i columns has no note about columns", async (width) => {
  const row = Array.from({ length: width }, (_, i) => (i === 0 ? "00:00:01:00" : `c${i}`));
  const app = await open(csv([row]));
  const dialog = await start(app);
  expect(dialog.getAllByRole("combobox", { name: /^Column \d+$/ })).toHaveLength(width);
  expect(dialog.queryByText(/columns are used/)).toBeNull();
});

test("a file with no rows says there is nothing to import", async () => {
  const app = await open(csv([]));
  const dialog = await start(app);
  expect((await dialog.findByRole("alert")).textContent).toContain("no rows");
});

test("Cancel changes nothing", async () => {
  const app = await open(SAMPLE);
  const before = useDocument.getState().document;
  const dialog = await start(app);
  await app.user.click(dialog.getByRole("button", { name: "Cancel" }));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(useDocument.getState().document).toBe(before);
  expect(useSession.getState().notice).toBeNull();
});

test("the dialog is in Vietnamese when the language is", async () => {
  const backend = new MemoryBackend();
  backend.seedTable(FILE, SAMPLE);
  backend.seedMedia("/music/song.wav", silence(48000, 60));
  const app = await startApp(backend, "vi");
  backend.seedProject("/shows/a.cuebo", sampleProject(["/music/song.wav"]));
  await act(() => app.services.lifecycle.openProject("/shows/a.cuebo"));
  backend.queuePick(FILE);
  await app.user.keyboard("{Control>}{Shift>}i{/Shift}{/Control}");
  const dialog = within(await screen.findByRole("dialog", { name: "Nhập cue" }));
  expect(status(dialog)).toBe("Sẽ nhập 10 cue.");
  expect(dialog.getByRole("button", { name: "Nhập" })).toBeTruthy();
});

test.each<[string, BackendError, string]>([
  ["a binary file", { code: "notText", message: "the file is not text" }, "This file is not text."],
  [
    "a file that is too large",
    { code: "tooLarge", message: "the table is too large" },
    "The file is too large: up to 8 MB and 50,000 rows.",
  ],
])("%s shows one sentence, without the raw backend message", async (_name, error, text) => {
  const app = await open(error);
  const dialog = await start(app);
  const alert = await dialog.findByRole("alert");
  expect(alert.textContent).toBe(text);
});

test("an unreadable file still shows the backend detail after the sentence", async () => {
  const message = "Permission denied (os error 13) at path /in/cues.csv";
  const app = await open({ code: "io", message });
  const dialog = await start(app);
  const alert = await dialog.findByRole("alert");
  expect(alert.textContent).toBe(`The file could not be read or written. ${message}`);
});

test("a failure without a code shows its message after the sentence, as one with a code does", async () => {
  for (const thrown of [new Error("disk gone"), "disk gone"]) {
    const app = await open(csv([["00:00:01:00", "1"]]));
    vi.spyOn(app.backend, "readTable").mockRejectedValueOnce(thrown);
    const dialog = await start(app);
    const alert = await dialog.findByRole("alert");
    expect(alert.textContent).toBe("The file could not be read or written. disk gone");
    act(() => useUi.setState({ importOpen: false }));
    app.view.unmount();
  }
});

const XML = "/in/show.xml";
const SEQ = "ShowData.DataPools.Default.Sequences.1";

const ma3 = (tracks: string, version = "2.5.1.1") =>
  `\uFEFF<?xml version="1.0" encoding="UTF-8"?>\n<GMA3 DataVersion="${version}"><Timecode TCSlot="0" FrameReadout="25 fps"><TrackGroup><MarkerTrack Name="Marker"/>${tracks}</TrackGroup></Timecode></GMA3>`;

const ma3Event = (time: string, token: string, destination: string, value?: string) =>
  `<CmdEvent Name="${token}" Time="${time}" CueDestination="${destination}"><RealtimeCmd Type="Key" ExecToken="${token}"${value === undefined ? "" : ` ValCueDestination="${value}"`}/></CmdEvent>`;

const ma3Track = (name: string | null, ...events: string[]) =>
  `<Track${name === null ? "" : ` Name="${name}"`} Target="${SEQ}"><TimeRange Duration="To End"><CmdSubTrack>${events.join("")}</CmdSubTrack></TimeRange></Track>`;

async function openXml(text: string) {
  const app = await open(null);
  await app.backend.writeText(XML, text, "replace");
  return app;
}

test("a grandMA3 timecode brings its cues into the selected track at that track's frames", async () => {
  const app = await openXml(
    ma3(
      ma3Track(
        "Song",
        ma3Event("1.000", "Goto", "Cue 1", "0.6.0.1000"),
        ma3Event("2.340", "Goto", "Điệp khúc", "0.6.0.2500"),
      ),
    ),
  );
  const dialog = await start(app, "keys", XML);
  expect(dialog.queryByRole("table")).toBeNull();
  expect(dialog.queryByRole("combobox", { name: "grandMA3 track" })).toBeNull();
  expect(status(dialog)).toBe("2 cues will be imported.");
  await app.user.click(dialog.getByRole("button", { name: "Import" }));
  const trackId = useDocument.getState().selectedTrackId;
  // The sample track runs at 30 fps: 2.34 s is frame 70.2, so 70.
  expect(cues().map((cue) => [cue.trackId, cue.frame, cue.number, cue.label])).toEqual([
    [trackId, 30, "1", ""],
    [trackId, 70, "2.5", "Điệp khúc"],
  ]);
  expect(screen.getByRole("status").textContent).toContain("Imported 2 cues.");
});

test("with several tracks the grandMA3 track to import is chosen, by name or by place", async () => {
  const app = await openXml(
    ma3(
      ma3Track("Intro", ma3Event("1.000", "Goto", "Cue 1", "0.6.0.1000")) +
        ma3Track(
          null,
          ma3Event("3.000", "Goto", "Cue 7", "0.6.1.7000"),
          ma3Event("4.000", "Goto", "Cue 8", "0.6.1.8000"),
        ),
    ),
  );
  const dialog = await start(app, "keys", XML);
  const choice = dialog.getByRole("combobox", { name: "grandMA3 track" }) as HTMLSelectElement;
  expect(Array.from(choice.options).map((option) => option.textContent)).toEqual([
    "Intro",
    "Track 2",
  ]);
  expect(status(dialog)).toBe("1 cue will be imported.");
  await app.user.selectOptions(choice, "Track 2");
  expect(status(dialog)).toBe("2 cues will be imported.");
  await app.user.click(dialog.getByRole("button", { name: "Import" }));
  expect(cues().map((cue) => [cue.frame, cue.number])).toEqual([
    [90, "7"],
    [120, "8"],
  ]);
});

test("Go+ events, an old file and the events left out are each named", async () => {
  const app = await openXml(
    ma3(
      ma3Track(
        "Song",
        ma3Event("1.000", "Go+", "Cue 1", "0.6.0.1000"),
        ma3Event("2.000", "Flash", "Cue 2", "0.6.0.2000"),
        ma3Event("3.000", "Goto", "Cue 3"),
        ma3Event("later", "Goto", "Cue 4", "0.6.0.4000"),
      ),
      "1.9.7.0",
    ),
  );
  const dialog = await start(app, "keys", XML);
  expect(dialog.getByText(/before version 2\.0/)).toBeTruthy();
  expect(dialog.getByText(/1 Go\+ event is imported as a cue/)).toBeTruthy();
  expect(status(dialog)).toContain("1 cue will be imported.");
  expect(status(dialog)).toContain("not a Goto or Go+: 1");
  expect(status(dialog)).toContain("no cue to go to: 1");
  expect(status(dialog)).toContain("unreadable time: 1");
  await app.user.click(dialog.getByRole("button", { name: "Import" }));
  expect(screen.getByRole("status").textContent).toContain("not a Goto or Go+: 1");
});

test.each([
  [
    "XML that is not a grandMA3 timecode",
    "<Project><Cue/></Project>",
    "This file is not a grandMA2 or grandMA3 timecode export.",
  ],
  [
    "a timecode with no event that goes to a cue",
    ma3(ma3Track("Song", ma3Event("1.000", "Flash", "Cue 1", "0.6.0.1000"))),
    "This timecode has no event that can be read as a cue of a sequence.",
  ],
])("%s says so", async (_name, text, message) => {
  const app = await openXml(text);
  const dialog = await start(app, "keys", XML);
  expect((await dialog.findByRole("alert")).textContent).toBe(message);
});

test("a grandMA3 file that cannot be read shows the backend detail", async () => {
  const app = await open(null);
  const dialog = await start(app, "keys", XML);
  expect((await dialog.findByRole("alert")).textContent).toBe(
    `The file could not be read or written. No such file: ${XML}`,
  );
});

const ma2 = (...tracks: string[]) =>
  `\uFEFF<?xml version="1.0" encoding="utf-8"?>\n<MA xmlns="http://schemas.malighting.de/grandma2/xml/MA" major_vers="3" minor_vers="9" stream_vers="63"><Timecode index="0" name="Show">${tracks.join("")}</Timecode></MA>`;

const ma2Track = (object: string, ...events: string[]) =>
  `<Track index="0"><Object name="${object}"><No>30</No><No>1</No><No>1</No><No>1</No></Object><SubTrack index="0">${events.join("")}</SubTrack></Track>`;

const ma2Event = (time: number, command: string, cue: string, step: number) =>
  `<Event time="${time}" command="${command}" step="${step}"><Cue name="${cue}"><No>1</No><No>1</No><No>${step}</No></Cue></Event>`;

const MA2_SEQUENCE = `<?xml version="1.0" encoding="utf-8"?><MA xmlns="http://schemas.malighting.de/grandma2/xml/MA"><Sequ index="0" name="S"><Cue index="1"><Number number="4" sub_number="0" /><CuePart index="0" name="Four" /></Cue><Cue index="2"><Number number="7" sub_number="500" /><CuePart index="0" name="" /></Cue></Sequ></MA>`;

test("a grandMA2 timecode brings its Gotos in, numbered from the cue names", async () => {
  const app = await openXml(
    ma2(
      ma2Track(
        "S 1.1",
        ma2Event(30, "Goto", "Mở đầu 1", 1),
        ma2Event(45, "Go", "Mở đầu 1", 1),
        ma2Event(70, "Goto", "2.5", 2),
      ),
    ),
  );
  const dialog = await start(app, "keys", XML);
  expect(dialog.queryByRole("combobox", { name: "grandMA2 track" })).toBeNull();
  expect(dialog.queryByRole("button", { name: "Choose Sequence File…" })).toBeNull();
  expect(status(dialog)).toBe("2 cues will be imported. Left out: not a Goto: 1.");
  await app.user.click(dialog.getByRole("button", { name: "Import" }));
  // Thirtieths: 70 is 2.33 s, frame 70 of the 30 fps sample track.
  expect(cues().map((cue) => [cue.frame, cue.number, cue.label])).toEqual([
    [30, "1", "Mở đầu"],
    [70, "2.5", ""],
  ]);
});

test("without numbers in the names a grandMA2 sequence file gives them", async () => {
  const app = await openXml(
    ma2(
      ma2Track("S 1.1", ma2Event(30, "Goto", "Intro", 1)),
      ma2Track("S 1.2", ma2Event(30, "Goto", "A", 1), ma2Event(60, "Goto", "B", 2)),
    ),
  );
  await app.backend.writeText("/in/seq.xml", MA2_SEQUENCE, "replace");
  await app.backend.writeText("/in/not.xml", ma2(), "replace");
  const dialog = await start(app, "keys", XML);
  const choice = dialog.getByRole("combobox", { name: "grandMA2 track" }) as HTMLSelectElement;
  expect(Array.from(choice.options).map((option) => option.textContent)).toEqual([
    "Show: S 1.1",
    "Show: S 1.2",
  ]);
  await app.user.selectOptions(choice, "Show: S 1.2");
  expect(dialog.getByText(/2 events name no cue number/)).toBeTruthy();
  const pick = dialog.getByRole("button", { name: "Choose Sequence File…" });
  app.backend.queuePick("/in/not.xml");
  await app.user.click(pick);
  expect((await dialog.findByRole("alert")).textContent).toBe(
    "This file is not a grandMA2 sequence export.",
  );
  app.backend.queuePick("/in/seq.xml");
  await app.user.click(pick);
  await waitFor(() => expect(dialog.queryByText(/name no cue number/)).toBeNull());
  expect(dialog.queryByRole("alert")).toBeNull();
  // The file was picked for S 1.2 and is not S 1.1's.
  await app.user.selectOptions(choice, "Show: S 1.1");
  expect(dialog.getByText(/1 event names no cue number/)).toBeTruthy();
  expect(status(dialog)).toBe("1 cue will be imported.");
  await app.user.selectOptions(choice, "Show: S 1.2");
  await app.user.click(dialog.getByRole("button", { name: "Import" }));
  expect(cues().map((cue) => [cue.frame, cue.number, cue.label])).toEqual([
    [30, "4", "Four"],
    [60, "7.5", ""],
  ]);
});

test("a grandMA2 sequence file that gives no number says so, and the button waits for its pick", async () => {
  const app = await openXml(ma2(ma2Track("S 1.1", ma2Event(30, "Goto", "Intro", 3))));
  await app.backend.writeText("/in/seq.xml", MA2_SEQUENCE, "replace");
  const dialog = await start(app, "keys", XML);
  const pick = dialog.getByRole("button", { name: "Choose Sequence File…" }) as HTMLButtonElement;
  let answer: (path: string) => void = () => {};
  vi.spyOn(app.backend, "pickTableToImport").mockReturnValueOnce(
    new Promise((resolve) => {
      answer = resolve;
    }),
  );
  await app.user.click(pick);
  expect(pick.disabled).toBe(true);
  await act(async () => answer("/in/seq.xml"));
  await waitFor(() => expect(pick.disabled).toBe(false));
  expect(
    dialog.getByText("This sequence file has none of the cues these events go to."),
  ).toBeTruthy();
  expect(dialog.getByText(/1 event names no cue number/)).toBeTruthy();
});
