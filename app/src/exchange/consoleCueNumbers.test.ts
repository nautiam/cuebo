import { expect, test } from "vitest";
import { consoleCueNumbers, type PlacedCue } from "./consoleCueNumbers";

const cue = (id: string, number: string | null, trackId = "t1"): PlacedCue => ({
  id,
  trackId,
  number,
});

test("plain numbers with at most three decimals are kept", () => {
  const numbers = consoleCueNumbers([cue("a", "1"), cue("b", "2.5"), cue("c", "10.125")]);
  expect([...numbers]).toEqual([
    ["a", "1"],
    ["b", "2.5"],
    ["c", "10.125"],
  ]);
});

test("the others are numbered on from the track's largest plain number, in the order given", () => {
  const numbers = consoleCueNumbers([
    cue("p", "3.5"),
    cue("n", null),
    cue("q", "2"),
    cue("x", "A1"),
    cue("long", "1.2345"),
    cue("empty", ""),
  ]);
  expect([...numbers]).toEqual([
    ["p", "3.5"],
    ["n", "4"],
    ["q", "2"],
    ["x", "5"],
    ["long", "6"],
    ["empty", "7"],
  ]);
});

test("each track is numbered on its own, from 1 when it has no plain number", () => {
  const numbers = consoleCueNumbers([
    cue("a", "7", "t1"),
    cue("b", null, "t2"),
    cue("c", null, "t1"),
  ]);
  expect(numbers.get("b")).toBe("1");
  expect(numbers.get("c")).toBe("8");
});
