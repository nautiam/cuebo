import { expect, test } from "vitest";
import { renderPlan, scrollTopToShow, visibleRange } from "./cueWindow";

test("the range starts at the top and adds the overscan below the viewport", () => {
  expect(visibleRange(0, 300, 30, 5000, 10)).toEqual({ first: 0, last: 20 });
});

test("the range follows the scroll position, with overscan on both sides", () => {
  expect(visibleRange(3000, 300, 30, 5000, 10)).toEqual({ first: 90, last: 120 });
});

test("a partly visible row at the bottom is included", () => {
  expect(visibleRange(0, 310, 30, 5000, 0)).toEqual({ first: 0, last: 11 });
});

test("the range is clamped at the end of the list", () => {
  expect(visibleRange(149_900, 300, 30, 5000, 10)).toEqual({ first: 4986, last: 5000 });
  expect(visibleRange(999_999, 300, 30, 5000, 10)).toEqual({ first: 5000, last: 5000 });
});

test("an empty list has an empty range", () => {
  expect(visibleRange(0, 300, 30, 0, 10)).toEqual({ first: 0, last: 0 });
});

test("a viewport that was not measured shows everything", () => {
  expect(visibleRange(0, 0, 30, 40, 10)).toEqual({ first: 0, last: 40 });
});

const rows = (plan: ReturnType<typeof renderPlan>) =>
  plan.flatMap((item) => (item.kind === "row" ? [item.index] : []));
const total = (plan: ReturnType<typeof renderPlan>) =>
  plan.reduce((sum, item) => sum + (item.kind === "row" ? 1 : item.rows), 0);

test("the plan is a gap, the rows in view, and a gap", () => {
  const plan = renderPlan({ first: 10, last: 13 }, 100, []);
  expect(plan).toEqual([
    { kind: "gap", rows: 10 },
    { kind: "row", index: 10 },
    { kind: "row", index: 11 },
    { kind: "row", index: 12 },
    { kind: "gap", rows: 87 },
  ]);
});

test("a pinned row before the range, after it and inside it", () => {
  const plan = renderPlan({ first: 10, last: 13 }, 100, [2, 11, 50]);
  expect(rows(plan)).toEqual([2, 10, 11, 12, 50]);
  expect(plan[0]).toEqual({ kind: "gap", rows: 2 });
  expect(plan[2]).toEqual({ kind: "gap", rows: 7 });
  expect(total(plan)).toBe(100);
});

test("pinned rows next to the range leave no empty gap", () => {
  const plan = renderPlan({ first: 10, last: 12 }, 20, [9, 12]);
  expect(plan.some((item) => item.kind === "gap" && item.rows === 0)).toBe(false);
  expect(rows(plan)).toEqual([9, 10, 11, 12]);
  expect(total(plan)).toBe(20);
});

test("pins outside the list and repeated pins are ignored", () => {
  const plan = renderPlan({ first: 0, last: 2 }, 5, [7, -1, 3, 3]);
  expect(rows(plan)).toEqual([0, 1, 3]);
  expect(total(plan)).toBe(5);
});

test("rows plus gaps always add up to the count", () => {
  for (const [range, count, pins] of [
    [{ first: 0, last: 0 }, 0, []],
    [{ first: 0, last: 0 }, 9, [4]],
    [{ first: 0, last: 9 }, 9, []],
    [{ first: 3, last: 3 }, 9, [0, 8]],
    [{ first: 5000, last: 5000 }, 5000, [4999]],
  ] as const) {
    expect(total(renderPlan(range, count, pins))).toBe(count);
  }
});

// Rows of 30 px under a 30 px sticky header, in a 300 px viewport: rows sit at 30 + index x 30.
test("a row above the view scrolls up to it", () => {
  expect(scrollTopToShow(5, 30, 30, 3000, 300)).toBe(150);
});

test("a row below the view scrolls down until its bottom meets the bottom edge", () => {
  // Row 200 ends at 30 + 201 x 30 = 6060.
  expect(scrollTopToShow(200, 30, 30, 0, 300)).toBe(5760);
});

test("a row fully in view does not scroll", () => {
  expect(scrollTopToShow(3, 30, 30, 0, 300)).toBeNull();
  // Row 8 is [270, 300): its bottom on the bottom edge still counts as in view.
  expect(scrollTopToShow(8, 30, 30, 0, 300)).toBeNull();
  expect(scrollTopToShow(100, 30, 30, 2990, 300)).toBeNull();
});

test("a row partly under the sticky header scrolls up", () => {
  // Row 100 is [3030, 3060); the header covers up to 3000 + 30 + 10.
  expect(scrollTopToShow(100, 30, 30, 3010, 300)).toBe(3000);
});

test("a row partly past the bottom edge scrolls down", () => {
  // Row 9 is [300, 330).
  expect(scrollTopToShow(9, 30, 30, 0, 300)).toBe(30);
});

test("a viewport that was not measured never scrolls", () => {
  expect(scrollTopToShow(200, 30, 30, 0, 0)).toBeNull();
});
