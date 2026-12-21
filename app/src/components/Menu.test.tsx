import { fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, test, vi } from "vitest";
import { Menu, type MenuItem } from "./Menu";

function setup(
  items: MenuItem[] = [
    ["One", vi.fn()],
    ["Two", vi.fn()],
    ["Three", vi.fn()],
  ],
) {
  const user = userEvent.setup();
  render(
    <>
      <Menu label="Things" items={items} />
      <button type="button">After</button>
    </>,
  );
  const button = screen.getByRole("button", { name: "Things" });
  return { user, button, items };
}

const item = (name: string) => screen.getByRole("menuitem", { name });

test("opening the menu puts the keyboard on its first item", async () => {
  const { user, button } = setup();
  button.focus();
  await user.keyboard("{Enter}");
  expect(document.activeElement).toBe(item("One"));
});

test("arrows go round the items, Home and End to the ends, without reaching the page", async () => {
  const { user, button } = setup();
  const page = vi.fn();
  window.addEventListener("keydown", page);
  button.focus();
  await user.keyboard("{Enter}");
  await user.keyboard("{ArrowDown}");
  expect(document.activeElement).toBe(item("Two"));
  await user.keyboard("{ArrowDown}{ArrowDown}");
  expect(document.activeElement).toBe(item("One"));
  await user.keyboard("{ArrowUp}");
  expect(document.activeElement).toBe(item("Three"));
  await user.keyboard("{Home}");
  expect(document.activeElement).toBe(item("One"));
  await user.keyboard("{End}");
  expect(document.activeElement).toBe(item("Three"));
  window.removeEventListener("keydown", page);
  expect(page).not.toHaveBeenCalledWith(expect.objectContaining({ key: "ArrowDown" }));
});

test("a disabled item is passed over", async () => {
  const { user, button } = setup([
    ["One", vi.fn()],
    ["Two", vi.fn(), true],
    ["Three", vi.fn()],
  ]);
  button.focus();
  await user.keyboard("{Enter}{ArrowDown}");
  expect(document.activeElement).toBe(item("Three"));
});

test("ArrowUp and ArrowDown on the closed button open it at the last and the first item", async () => {
  const { user, button } = setup();
  button.focus();
  await user.keyboard("{ArrowUp}");
  expect(document.activeElement).toBe(item("Three"));
  await user.keyboard("{Escape}");
  expect(screen.queryByRole("menu")).toBeNull();
  expect(document.activeElement).toBe(button);
  await user.keyboard("{ArrowDown}");
  expect(document.activeElement).toBe(item("One"));
});

test("Tab leaves the menu and closes it", async () => {
  const { user, button } = setup();
  button.focus();
  await user.keyboard("{Enter}");
  await user.tab();
  expect(screen.queryByRole("menu")).toBeNull();
  expect(document.activeElement).toBe(screen.getByRole("button", { name: "After" }));
});

test("a chosen item gives the keyboard back to the menu's button", async () => {
  const { user, button, items } = setup();
  await user.click(button);
  await user.click(item("Two"));
  expect(items[1]?.[1]).toHaveBeenCalled();
  expect(screen.queryByRole("menu")).toBeNull();
  expect(document.activeElement).toBe(button);
});

test("an item takes Space as a press, not as the page's Play", async () => {
  const { user, button, items } = setup();
  const page = vi.fn();
  window.addEventListener("keydown", page);
  button.focus();
  await user.keyboard("{Enter}{ArrowDown} ");
  window.removeEventListener("keydown", page);
  expect(items[1]?.[1]).toHaveBeenCalled();
  expect(page).not.toHaveBeenCalledWith(expect.objectContaining({ key: " " }));
});

test("any other key in an open menu stays in the menu, Delete and Backspace included", async () => {
  const { user, button } = setup();
  const page = vi.fn();
  window.addEventListener("keydown", page);
  try {
    button.focus();
    await user.keyboard("{Enter}{ArrowDown}");
    page.mockClear();
    await user.keyboard("{Delete}{Backspace}");
    expect(page).not.toHaveBeenCalled();
  } finally {
    window.removeEventListener("keydown", page);
  }
});

test("a modifier combo in an open menu still reaches the page's shortcuts", async () => {
  const { user, button } = setup();
  const page = vi.fn();
  window.addEventListener("keydown", page);
  try {
    button.focus();
    await user.keyboard("{Enter}{ArrowDown}");
    page.mockClear();
    await user.keyboard("{Control>}s{/Control}");
    expect(page).toHaveBeenCalledWith(expect.objectContaining({ key: "s", ctrlKey: true }));
  } finally {
    window.removeEventListener("keydown", page);
  }
});

test("Tab in an open menu still moves the focus on and closes the menu", async () => {
  const { user, button } = setup();
  button.focus();
  await user.keyboard("{Enter}");
  await user.tab();
  expect(screen.queryByRole("menu")).toBeNull();
  expect(document.activeElement).toBe(screen.getByRole("button", { name: "After" }));
});

// WebKit does not focus a clicked button, so the click alone must hand focus back.
test("clicking the menu button again closes it and leaves the keyboard on the button", async () => {
  const { user, button } = setup();
  button.focus();
  await user.keyboard("{Enter}");
  fireEvent.click(button);
  expect(screen.queryByRole("menu")).toBeNull();
  expect(document.activeElement).toBe(button);
});
