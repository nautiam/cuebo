import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { screen, within } from "@testing-library/react";
import { expect, test } from "vitest";
import packageJson from "../../package.json";
import { openApp, sampleProject, startApp } from "../test/app";

// The same line as NOTICE: GPL-3 asks an interactive program to show it.
const copyright = readFileSync(resolve(process.cwd(), "../NOTICE"), "utf8").split("\n")[1] ?? "";

// Small enough that Vite inlines it, so the mark is told by its title.
const isMark = (image: HTMLElement) =>
  /<title>Cuebo mark<\/title>/.test(decodeURIComponent(image.getAttribute("src") ?? ""));

test("About shows the logo, the version, the copyright and the licence", async () => {
  const { user } = await openApp(sampleProject());
  await user.click(screen.getByRole("button", { name: "Tools" }));
  await user.click(screen.getByRole("menuitem", { name: "About Cuebo" }));
  const dialog = screen.getByRole("dialog", { name: "About Cuebo" });
  const logo = within(dialog).getByRole("img", { name: "Cuebo" });
  // Over Vite's 4 KB inline limit, so the logo comes as a file URL.
  expect(logo.getAttribute("src")).toMatch(/cuebo-logo_ngang_nen-toi\.svg$/);
  within(dialog).getByText(`Version ${packageJson.version}`);
  within(dialog).getByText(/GPL-3\.0-or-later/);
  expect(copyright).toMatch(/^Copyright \(C\) \d{4} /);
  within(dialog).getByText(copyright);
  within(dialog).getByText("Comes with absolutely no warranty.");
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
  within(dialog).getByText(copyright);
  within(dialog).getByText("Không có bất kỳ bảo hành nào.");
});

test("the start screen carries the mark", async () => {
  const { view } = await startApp();
  const mark = view.container.querySelector(".start-mark");
  expect(mark instanceof HTMLElement && isMark(mark)).toBe(true);
});

test("closing About gives the keyboard back to the Tools button it was opened from", async () => {
  const { user } = await openApp(sampleProject());
  const tools = screen.getByRole("button", { name: "Tools" });
  tools.focus();
  await user.keyboard("{Enter}{End}{Enter}");
  screen.getByRole("dialog", { name: "About Cuebo" });
  await user.keyboard("{Escape}");
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(document.activeElement).toBe(tools);
});
