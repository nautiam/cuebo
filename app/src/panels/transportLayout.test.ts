import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { expect, test } from "vitest";

const read = (path: string) => readFileSync(resolve(process.cwd(), path), "utf8");
const CSS = read("src/panels/transport.css");
const MIN_WIDTH: number = JSON.parse(read("src-tauri/tauri.conf.json")).app.windows[0].minWidth;

const rule = (selector: string) => {
  const start = CSS.indexOf(`\n${selector} {`);
  expect(start, selector).toBeGreaterThanOrEqual(0);
  return CSS.slice(start, CSS.indexOf("}", start));
};

// jsdom lays nothing out: these pin what keeps the bar from overlapping at the smallest window.
test("the progress keeps room for its two times and a bar", () => {
  const width = Number(rule(".transport-progress").match(/min-width: (\d+)px;/)?.[1]);
  expect(width).toBeGreaterThanOrEqual(200);
});

test("the buttons keep their size", () => {
  expect(rule(".region-transport > .icon-button,\n.transport-buttons")).toContain("flex: none;");
});

test("the dB numbers go at the smallest window", () => {
  const query = CSS.match(
    /@media \(max-width: (\d+)px\) \{\s*\.transport-level-db \{\s*display: none;/,
  );
  expect(Number(query?.[1])).toBeGreaterThan(MIN_WIDTH);
});

test("a notice shrinks to an ellipsis instead of pushing the bar over", () => {
  const notice = rule(".transport-notice");
  for (const declaration of [
    "flex: 0 1 auto;",
    "min-width: 0;",
    "overflow: hidden;",
    "text-overflow: ellipsis;",
    "white-space: nowrap;",
  ]) {
    expect(notice).toContain(declaration);
  }
});

test("an alert is cut like any notice, but only after the sliders gave way", () => {
  expect(rule(".transport-notice-alert")).not.toContain("flex");
  const levels = rule(".region-transport:has(.transport-notice-alert) .transport-levels");
  expect(Number(levels.match(/flex-shrink: (\d+);/)?.[1])).toBeGreaterThanOrEqual(100000);
  // Beside the dB numbers, the floor below is too narrow.
  expect(rule(".region-transport:has(.transport-notice-alert) .transport-level-db")).toContain(
    "display: none;",
  );
  // In Show Mode too: OUT and Mute LTC must stay within reach during a show.
  const floor = rule(".transport-levels");
  expect(Number(floor.match(/min-width: (\d+)px;/)?.[1])).toBeGreaterThanOrEqual(160);
});

test("in a narrow window the Show Mode label makes room for an alert beside the chasing one", () => {
  const query = CSS.match(
    /@media \(max-width: (\d+)px\) \{\s*\.region-transport:has\(\.chasing-label\):has\(\.transport-notice-alert\) \.show-mode-label \{\s*display: none;/,
  );
  expect(Number(query?.[1])).toBeGreaterThan(MIN_WIDTH);
});
