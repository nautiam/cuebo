import { act, screen } from "@testing-library/react";
import { expect, test } from "vitest";
import { MemoryBackend } from "../backend/memory";
import { openApp, sampleProject } from "../test/app";

test("Tools › Open Log Folder asks the shell to show the log folder", async () => {
  const backend = new MemoryBackend();
  const { user } = await openApp(sampleProject(), backend);
  await user.click(screen.getByRole("button", { name: "Tools" }));
  await user.click(screen.getByRole("menuitem", { name: "Open Log Folder" }));
  expect(backend.logFolderOpens).toBe(1);
});

test("the macOS menu's Open Log Folder does the same", async () => {
  const backend = new MemoryBackend();
  await openApp(sampleProject(), backend);
  await act(async () => backend.chooseMenuItem("openLogFolder"));
  expect(backend.logFolderOpens).toBe(1);
});
