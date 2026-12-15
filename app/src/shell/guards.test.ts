import { afterEach, beforeEach, expect, test } from "vitest";
import { installPageGuards } from "./guards";

let uninstall: () => void;

beforeEach(() => {
  uninstall = installPageGuards(window);
});

afterEach(() => {
  uninstall();
  document.body.replaceChildren();
});

interface Held {
  ctrl?: boolean;
  shift?: boolean;
  alt?: boolean;
  meta?: boolean;
}

function press(key: string, held: Held = {}): KeyboardEvent {
  const event = new KeyboardEvent("keydown", {
    key,
    ctrlKey: held.ctrl ?? false,
    shiftKey: held.shift ?? false,
    altKey: held.alt ?? false,
    metaKey: held.meta ?? false,
    bubbles: true,
    cancelable: true,
  });
  document.body.dispatchEvent(event);
  return event;
}

function rightClick(target: Element): MouseEvent {
  const event = new MouseEvent("contextmenu", { bubbles: true, cancelable: true });
  target.dispatchEvent(event);
  return event;
}

function add<K extends keyof HTMLElementTagNameMap>(tag: K, attrs: Record<string, string> = {}) {
  const element = document.createElement(tag);
  for (const [name, value] of Object.entries(attrs)) element.setAttribute(name, value);
  document.body.append(element);
  return element;
}

test("reload keys are swallowed", () => {
  expect(press("F5").defaultPrevented).toBe(true);
  expect(press("r", { ctrl: true }).defaultPrevented).toBe(true);
  expect(press("R", { ctrl: true, shift: true }).defaultPrevented).toBe(true);
  expect(press("F5", { ctrl: true }).defaultPrevented).toBe(true);
  expect(press("r", { meta: true }).defaultPrevented).toBe(true);
  expect(press("R", { meta: true, shift: true }).defaultPrevented).toBe(true);
});

test("other keys pass", () => {
  expect(press("r").defaultPrevented).toBe(false);
  expect(press("e", { ctrl: true }).defaultPrevented).toBe(false);
  expect(press("z", { ctrl: true }).defaultPrevented).toBe(false);
  expect(press("s", { ctrl: true }).defaultPrevented).toBe(false);
  expect(press("F6").defaultPrevented).toBe(false);
  expect(press("r", { alt: true }).defaultPrevented).toBe(false);
});

test("the guard does not stop the event from reaching the app", () => {
  let seen = false;
  const listen = () => {
    seen = true;
  };
  window.addEventListener("keydown", listen);
  press("F5");
  window.removeEventListener("keydown", listen);
  expect(seen).toBe(true);
});

test("the page menu is suppressed outside text fields", () => {
  expect(rightClick(add("div")).defaultPrevented).toBe(true);
  expect(rightClick(add("input", { type: "text" })).defaultPrevented).toBe(false);
  expect(rightClick(add("input")).defaultPrevented).toBe(false);
  expect(rightClick(add("textarea")).defaultPrevented).toBe(false);
  const editable = add("div", { contenteditable: "true" });
  const child = document.createElement("span");
  editable.append(child);
  expect(rightClick(child).defaultPrevented).toBe(false);
  expect(rightClick(add("input", { type: "range" })).defaultPrevented).toBe(true);
  expect(rightClick(add("input", { type: "checkbox" })).defaultPrevented).toBe(true);
});

test("uninstalling removes both guards", () => {
  uninstall();
  expect(press("F5").defaultPrevented).toBe(false);
  expect(rightClick(add("div")).defaultPrevented).toBe(false);
});
