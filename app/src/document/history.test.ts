import { expect, test } from "vitest";
import { apply, createHistory, HISTORY_LIMIT, isDirty, markSaved, redo, undo } from "./history";

test("undo and redo walk the states", () => {
  let h = createHistory("a", true);
  h = apply(h, "b");
  h = apply(h, "c");
  expect(h.present).toBe("c");
  h = undo(h);
  expect(h.present).toBe("b");
  h = undo(h);
  expect(h.present).toBe("a");
  expect(undo(h)).toBe(h);
  h = redo(redo(h));
  expect(h.present).toBe("c");
  expect(redo(h)).toBe(h);
});

test("apply after undo drops the redo branch", () => {
  let h = apply(apply(createHistory("a", true), "b"), "c");
  h = apply(undo(h), "d");
  expect(h.present).toBe("d");
  expect(h.future).toEqual([]);
  expect(undo(h).present).toBe("b");
});

test("history keeps at most 200 past states", () => {
  let h = createHistory(0, true);
  for (let i = 1; i <= HISTORY_LIMIT + 50; i++) h = apply(h, i);
  expect(HISTORY_LIMIT).toBe(200);
  expect(h.past.length).toBe(200);
  expect(h.past[0]).toBe(50);
});

test("dirty follows the saved state, not the stack depth", () => {
  let h = createHistory({ n: 1 }, true);
  expect(isDirty(h)).toBe(false);
  h = apply(h, { n: 2 });
  expect(isDirty(h)).toBe(true);
  h = markSaved(h);
  expect(isDirty(h)).toBe(false);
  h = undo(h);
  expect(isDirty(h)).toBe(true);
  h = redo(h);
  expect(isDirty(h)).toBe(false);
});

test("a document that was never saved is dirty from the start", () => {
  expect(isDirty(createHistory("a", false))).toBe(true);
});

test("applying the same document changes nothing", () => {
  const h = apply(createHistory("a", true), "b");
  expect(apply(h, h.present)).toBe(h);
});
