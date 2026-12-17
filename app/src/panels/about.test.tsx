import { screen, within } from "@testing-library/react";
import { expect, test } from "vitest";
import packageJson from "../../package.json";
import { openApp, sampleProject, startApp } from "../test/app";

// Small enough that Vite inlines it, so the mark is told by its title.
const isMark = (image: HTMLElement) =>
  /<title>Cuebo mark<\/title>/.test(decodeURIComponent(image.getAttribute("src") ?? ""));

test("About shows the mark, the name, the version and the licence", async () => {
  const { user } = await openApp(sampleProject());
  await user.click(screen.getByRole("button", { name: "Tools" }));
  await user.click(screen.getByRole("menuitem", { name: "About Cuebo" }));
  const dialog = screen.getByRole("dialog", { name: "About Cuebo" });
  const mark = dialog.querySelector("img");
  expect(mark && isMark(mark)).toBe(true);
  within(dialog).getByText("Cuebo");
  within(dialog).getByText(`Version ${packageJson.version}`);
  within(dialog).getByText(/GPL-3\.0-or-later/);
  await user.click(within(dialog).getByRole("button", { name: "Close" }));
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("About is there in Vietnamese too", async () => {
  const { user } = await startApp(undefined, "vi");
  await user.click(screen.getByRole("button", { name: "Dự án mới" }));
  await user.click(screen.getByRole("button", { name: "Công cụ" }));
  await user.click(screen.getByRole("menuitem", { name: "Giới thiệu Cuebo" }));
  const dialog = screen.getByRole("dialog", { name: "Giới thiệu Cuebo" });
  within(dialog).getByText(`Phiên bản ${packageJson.version}`);
  within(dialog).getByText(/GPL-3\.0-or-later/);
});

test("the start screen carries the mark", async () => {
  const { view } = await startApp();
  const mark = view.container.querySelector(".start-mark");
  expect(mark instanceof HTMLElement && isMark(mark)).toBe(true);
});
