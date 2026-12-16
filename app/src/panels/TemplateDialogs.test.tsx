import { act, screen, waitFor, within } from "@testing-library/react";
import { expect, test } from "vitest";
import { MemoryBackend } from "../backend/memory";
import { useDocument } from "../document/store";
import { useSession } from "../project/session";
import { openApp, sampleProject, startApp } from "../test/app";

const typeNames = () => useDocument.getState().document.cueTypes.map((type) => type.name);

async function fromMenu(app: Awaited<ReturnType<typeof startApp>>, item: string) {
  await app.user.click(screen.getByRole("button", { name: "Project menu" }));
  await app.user.click(screen.getByRole("menuitem", { name: item }));
  return within(await screen.findByRole("dialog"));
}

test("New Project with a template starts with that template's types", async () => {
  const backend = new MemoryBackend();
  backend.seedTemplate("Tour", [
    { name: "Smoke", color: "#112233" },
    { name: "Lighting", color: "#445566" },
  ]);
  const app = await startApp(backend);
  const choice = await screen.findByRole("combobox", { name: "Cue types" });
  await waitFor(() => expect(within(choice).getByRole("option", { name: "Tour" })).toBeTruthy());
  await app.user.selectOptions(choice, "Tour");
  await app.user.click(screen.getByRole("button", { name: "New Project" }));
  expect(useSession.getState().screen).toBe("project");
  expect(useDocument.getState().document.cueTypes).toMatchObject([
    { name: "Smoke", color: "#112233" },
    { name: "Lighting", color: "#445566" },
  ]);
});

test("a template that cannot be read leaves the start screen up and says why", async () => {
  const backend = new MemoryBackend();
  backend.seedTemplate("Broken", { code: "notATemplate", message: "not a Cuebo template" });
  const app = await startApp(backend);
  const choice = await screen.findByRole("combobox", { name: "Cue types" });
  await waitFor(() => expect(within(choice).getByRole("option", { name: "Broken" })).toBeTruthy());
  await app.user.selectOptions(choice, "Broken");
  await app.user.click(screen.getByRole("button", { name: "New Project" }));
  expect(useSession.getState().screen).toBe("start");
  const alert = screen.getByRole("alert");
  expect(alert.textContent).toContain("Could not read the template Broken");
  expect(alert.textContent).toContain("This is not a Cuebo template.");
  expect(alert.textContent?.match(/not a cuebo template/gi)).toHaveLength(1);
});

test("Save Template asks for a name and saves every type's name and colour in order", async () => {
  const backend = new MemoryBackend();
  const app = await openApp(sampleProject(), backend);
  const dialog = await fromMenu(app, "Save Template…");
  await app.user.type(dialog.getByRole("textbox", { name: "Template name" }), "Tour 2027");
  await app.user.click(dialog.getByRole("button", { name: "Save" }));
  expect(screen.queryByRole("dialog")).toBeNull();
  const saved = await backend.loadTemplate("Tour 2027");
  expect(saved).toEqual(
    useDocument.getState().document.cueTypes.map(({ name, color }) => ({ name, color })),
  );
  expect(screen.getByRole("status").textContent).toContain("Saved the template Tour 2027.");
});

test("saving over a template asks first", async () => {
  const backend = new MemoryBackend();
  backend.seedTemplate("Tour", [{ name: "Smoke", color: "#112233" }]);
  const app = await openApp(sampleProject(), backend);
  const dialog = await fromMenu(app, "Save Template…");
  await app.user.type(dialog.getByRole("textbox", { name: "Template name" }), "Tour");
  await app.user.click(dialog.getByRole("button", { name: "Save" }));
  const confirm = within(await screen.findByRole("dialog", { name: "Replace the template Tour?" }));
  expect(await backend.loadTemplate("Tour")).toEqual([{ name: "Smoke", color: "#112233" }]);
  await app.user.click(confirm.getByRole("button", { name: "Replace" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(await backend.loadTemplate("Tour")).toHaveLength(typeNames().length);
});

test("the replace question puts the keyboard on its Replace button", async () => {
  const backend = new MemoryBackend();
  backend.seedTemplate("Tour", [{ name: "Smoke", color: "#112233" }]);
  const app = await openApp(sampleProject(), backend);
  const dialog = await fromMenu(app, "Save Template…");
  await app.user.type(dialog.getByRole("textbox", { name: "Template name" }), "Tour");
  await app.user.keyboard("{Enter}");
  const confirm = within(await screen.findByRole("dialog", { name: "Replace the template Tour?" }));
  const replace = confirm.getByRole("button", { name: "Replace" });
  expect(document.activeElement).toBe(replace);
  await app.user.keyboard("{Enter}");
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(await backend.loadTemplate("Tour")).toHaveLength(typeNames().length);
});

test("a name the system cannot store is refused with the reason", async () => {
  const backend = new MemoryBackend();
  const app = await openApp(sampleProject(), backend);
  const dialog = await fromMenu(app, "Save Template…");
  const field = dialog.getByRole("textbox", { name: "Template name" });
  await app.user.type(field, "a/b");
  await app.user.click(dialog.getByRole("button", { name: "Save" }));
  expect(screen.getByRole("dialog")).toBeTruthy();
  expect(dialog.getByRole("alert").textContent).toContain("cannot contain");
  expect(field.getAttribute("aria-invalid")).toBe("true");
  expect(await backend.listTemplates()).toEqual([]);
});

test("Load Template adds the missing types as one undo step and says how many", async () => {
  const backend = new MemoryBackend();
  backend.seedTemplate("Tour", [
    { name: "Lighting", color: "#445566" },
    { name: "Smoke", color: "#112233" },
    { name: "Haze", color: "#223344" },
  ]);
  const app = await openApp(sampleProject(), backend);
  const before = typeNames();
  let dialog = await fromMenu(app, "Load Template…");
  await app.user.click(dialog.getByRole("radio", { name: "Tour" }));
  await app.user.click(dialog.getByRole("button", { name: "Load" }));
  await waitFor(() => expect(typeNames()).toEqual([...before, "Smoke", "Haze"]));
  expect(screen.getByRole("status").textContent).toContain("Added 2 cue types from Tour.");
  act(() => useDocument.getState().undo());
  expect(typeNames()).toEqual(before);
  act(() => useDocument.getState().redo());

  dialog = await fromMenu(app, "Load Template…");
  await app.user.click(dialog.getByRole("radio", { name: "Tour" }));
  await app.user.click(dialog.getByRole("button", { name: "Load" }));
  await waitFor(() =>
    expect(screen.getByRole("status").textContent).toContain(
      "Every cue type in Tour is already there.",
    ),
  );
});
