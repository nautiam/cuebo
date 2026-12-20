import { act, fireEvent, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import type { Cue, ProjectDocument } from "../backend/port";
import { isShown } from "../document/cueQueries";
import { useDocument } from "../document/store";
import { openApp, sampleProject } from "../test/app";
import { useUi } from "./ui";

class FakeResizeObserver {
  observe() {}
  unobserve() {}
  disconnect() {}
}

beforeEach(() => {
  vi.stubGlobal("ResizeObserver", FakeResizeObserver);
});

function withCues(doc: ProjectDocument, typeIndex: number, count: number): ProjectDocument {
  const cues: Cue[] = Array.from({ length: count }, (_, i) => ({
    id: `cue-${i}`,
    trackId: doc.tracks[0]?.id ?? "",
    frame: i * 10,
    typeId: doc.cueTypes[typeIndex]?.id ?? "",
    label: "",
    number: null,
    fadeUp: null,
    fadeDown: null,
    fadeToNext: false,
    note: "",
    trigger: null,
    osc: "",
    command: "",
  }));
  return { ...doc, cues };
}

async function openDialog(doc = sampleProject(["/music/song.wav"])) {
  const app = await openApp(doc);
  act(() => useUi.setState({ cueTypesOpen: true }));
  return { ...app, dialog: screen.getByRole("dialog", { name: "Cue Types" }) };
}

const types = () => useDocument.getState().document.cueTypes;
const steps = () => useDocument.getState().history.past.length;
const row = (dialog: HTMLElement, name: string) =>
  within(dialog)
    .getAllByRole("listitem")
    .find((item) =>
      within(item).queryByRole("textbox", { name: `Name of ${name}` }),
    ) as HTMLElement;

// First in the file, it pays for the first render of the whole app.
test("adds a type; an empty, long or repeated name is refused with the reason", async () => {
  const { user, dialog } = await openDialog();
  const field = within(dialog).getByRole("textbox", { name: "New type name" });
  const add = within(dialog).getByRole("button", { name: "Add Type" });
  await user.click(add);
  expect(within(dialog).getByRole("alert").textContent).toBe("Type a name.");
  await user.type(field, "x".repeat(41));
  await user.click(add);
  expect(within(dialog).getByRole("alert").textContent).toBe("Use 40 characters or fewer.");
  await user.clear(field);
  await user.type(field, " lighting ");
  await user.click(add);
  expect(within(dialog).getByRole("alert").textContent).toBe(
    "Another cue type already has this name.",
  );
  expect(types()).toHaveLength(7);
  await user.clear(field);
  await user.type(field, "Rigging{Enter}");
  expect(
    types()
      .map((type) => type.name)
      .at(-1),
  ).toBe("Rigging");
  expect(within(dialog).queryByRole("alert")).toBeNull();
  expect((field as HTMLInputElement).value).toBe("");
  expect(row(dialog, "Rigging")).toBeTruthy();
  // Enter adds the type; it does not press Done.
  expect(screen.getByRole("dialog", { name: "Cue Types" })).toBeTruthy();
}, 30_000);

test("renames, recolours, hides, locks and reorders, each as one undo step", async () => {
  const { user, dialog } = await openDialog();
  const before = steps();
  const name = within(row(dialog, "Lighting")).getByRole("textbox", { name: "Name of Lighting" });
  await user.clear(name);
  await user.type(name, "Lights{Enter}");
  expect(types()[0]?.name).toBe("Lights");
  expect(steps()).toBe(before + 1);
  expect(screen.getByRole("dialog", { name: "Cue Types" })).toBeTruthy();

  const lights = row(dialog, "Lights");
  fireEvent.change(within(lights).getByLabelText("Colour of Lights"), {
    target: { value: "#123456" },
  });
  expect(types()[0]?.color).toBe("#123456");
  expect(steps()).toBe(before + 2);

  await user.click(within(lights).getByRole("checkbox", { name: "Shown" }));
  const { document, selectedTrackId } = useDocument.getState();
  expect(isShown(document, selectedTrackId, types()[0]?.id ?? "")).toBe(false);
  expect(steps()).toBe(before + 3);
  await user.click(within(lights).getByRole("checkbox", { name: "Locked" }));
  expect(types()[0]?.locked).toBe(true);
  expect(steps()).toBe(before + 4);
  await user.click(within(lights).getByRole("button", { name: "Move Lights down" }));
  expect(
    types()
      .map((type) => type.name)
      .slice(0, 2),
  ).toEqual(["Sound", "Lights"]);
  expect(steps()).toBe(before + 5);
  expect(
    within(row(dialog, "Sound")).getByRole("button", { name: "Move Sound up" }),
  ).toHaveProperty("disabled", true);

  const sound = within(row(dialog, "Sound")).getByRole("textbox", { name: "Name of Sound" });
  await user.clear(sound);
  await user.type(sound, "Video{Enter}");
  expect(within(row(dialog, "Sound")).getByRole("alert").textContent).toBe(
    "Another cue type already has this name.",
  );
  expect(steps()).toBe(before + 5);

  act(() => useDocument.getState().undo());
  expect(types()[0]?.name).toBe("Lights");
});

test("deleting a type with cues asks first and names the count", async () => {
  const { user, dialog } = await openDialog(withCues(sampleProject(["/music/song.wav"]), 0, 3));
  await user.click(within(row(dialog, "Sound")).getByRole("button", { name: "Delete Sound" }));
  expect(types().map((type) => type.name)).not.toContain("Sound");
  expect(screen.getAllByRole("dialog")).toHaveLength(1);

  await user.click(
    within(row(dialog, "Lighting")).getByRole("button", { name: "Delete Lighting" }),
  );
  const confirm = screen.getByRole("dialog", { name: "Delete Lighting and its 3 cues?" });
  await user.click(within(confirm).getByRole("button", { name: "Delete" }));
  expect(types().map((type) => type.name)).not.toContain("Lighting");
  expect(useDocument.getState().document.cues).toHaveLength(0);
  expect(screen.getAllByRole("dialog")).toHaveLength(1);
});

test("a locked type's delete button is marked off, says to unlock it and does nothing", async () => {
  const { user, dialog } = await openDialog(withCues(sampleProject(["/music/song.wav"]), 0, 1));
  act(() => {
    const store = useDocument.getState();
    store.setCueTypeLocked(store.document.cueTypes[0]?.id ?? "", true);
  });
  const button = within(row(dialog, "Lighting")).getByRole("button", {
    name: "Unlock Lighting to delete it",
  });
  expect(button.getAttribute("aria-disabled")).toBe("true");
  expect(button.getAttribute("title")).toBe("Unlock Lighting to delete it");
  await user.click(button);
  expect(screen.getAllByRole("dialog")).toHaveLength(1);
  expect(types().map((type) => type.name)).toContain("Lighting");
  expect(useDocument.getState().document.cues.length).toBeGreaterThan(0);
});

test("Escape closes only the confirmation, not the dialog under it", async () => {
  const { user, dialog } = await openDialog(withCues(sampleProject(["/music/song.wav"]), 0, 1));
  await user.click(
    within(row(dialog, "Lighting")).getByRole("button", { name: "Delete Lighting" }),
  );
  expect(screen.getByRole("dialog", { name: "Delete Lighting and its 1 cue?" })).toBeTruthy();
  await user.keyboard("{Escape}");
  expect(screen.getAllByRole("dialog")).toHaveLength(1);
  expect(screen.getByRole("dialog", { name: "Cue Types" })).toBeTruthy();
  expect(types()).toHaveLength(7);
  await user.keyboard("{Escape}");
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("Shift+Tab from the dialog box itself stays inside", async () => {
  const { user, dialog } = await openDialog();
  dialog.focus();
  await user.tab({ shift: true });
  expect(document.activeElement).toBe(within(dialog).getByRole("button", { name: "Done" }));
  dialog.focus();
  await user.tab();
  expect(dialog.contains(document.activeElement)).toBe(true);
  expect(document.activeElement).not.toBe(dialog);
});

test("Tab stays inside the open dialog", async () => {
  const { user, dialog } = await openDialog();
  const done = within(dialog).getByRole("button", { name: "Done" });
  done.focus();
  await user.tab();
  expect(dialog.contains(document.activeElement)).toBe(true);
  expect(document.activeElement).not.toBe(done);
  const first = document.activeElement;
  await user.tab({ shift: true });
  expect(document.activeElement).toBe(done);
  await user.tab();
  expect(document.activeElement).toBe(first);
});

test("a type has a default OSC message, saved as one step and read like a cue's", async () => {
  const { user, dialog } = await openDialog();
  const input = within(row(dialog, "Lighting")).getByRole("textbox", {
    name: "Default OSC of Lighting",
  }) as HTMLInputElement;
  expect(input.value).toBe("");
  const before = steps();
  await user.type(input, "/type/go 1");
  await user.tab();
  expect(types()[0]?.osc).toBe("/type/go 1");
  expect(steps()).toBe(before + 1);
  expect(input.getAttribute("aria-invalid")).toBeNull();
  await user.clear(input);
  await user.type(input, "go");
  await user.tab();
  // What does not read is kept, shown red with the reason, and sent by no cue.
  expect(types()[0]?.osc).toBe("go");
  expect(input.getAttribute("aria-invalid")).toBe("true");
  expect(
    within(row(dialog, "Lighting")).getByText("Character 1: the address must start with /"),
  ).toBeTruthy();
  act(() => useDocument.getState().undo());
  expect(types()[0]?.osc).toBe("/type/go 1");
});

test("a default OSC message of more than 512 characters is refused with the reason", async () => {
  const { dialog } = await openDialog();
  const input = within(row(dialog, "Sound")).getByRole("textbox", {
    name: "Default OSC of Sound",
  }) as HTMLInputElement;
  fireEvent.change(input, { target: { value: `/a ${"x".repeat(600)}` } });
  fireEvent.blur(input);
  expect(types()[1]?.osc).toBe("");
  expect(within(row(dialog, "Sound")).getByRole("alert").textContent).toBe(
    "512 characters at most",
  );
});

test("per track the Shown box is the selected track's, and with no track it cannot be changed", async () => {
  const doc = sampleProject(["/music/a.wav", "/music/b.wav"]);
  const [first, second] = doc.tracks.map((track) => track.id);
  const { user, dialog } = await openDialog(doc);
  act(() => useDocument.getState().selectTrack(first ?? ""));
  const shown = () => within(row(dialog, "Sound")).getByRole("checkbox", { name: "Shown" });
  await user.click(shown());
  expect((shown() as HTMLInputElement).checked).toBe(false);
  act(() => useDocument.getState().selectTrack(second ?? ""));
  expect((shown() as HTMLInputElement).checked).toBe(true);
  act(() => useDocument.getState().selectTrack(null));
  expect((shown() as HTMLInputElement).disabled).toBe(true);
});
