import { expect, test } from "vitest";
import {
  type Fade,
  foldText,
  formatFade,
  formatSeconds,
  NO_FADE,
  numberSeries,
  parseCueNumber,
  parseFade,
  parseRenumber,
} from "./cueText";

const ok = <T>(value: T) => ({ ok: true, value });
const bad = (error: string) => ({ ok: false, error });
const fade = (fadeUp: number | null, fadeDown: number | null, fadeToNext = false): Fade => ({
  fadeUp,
  fadeDown,
  fadeToNext,
});

test("a cue number is whole or decimal", () => {
  expect(parseCueNumber("")).toEqual(ok(null));
  expect(parseCueNumber("   ")).toEqual(ok(null));
  expect(parseCueNumber(" 12 ")).toEqual(ok("12"));
  expect(parseCueNumber("5.1")).toEqual(ok("5.1"));
  expect(parseCueNumber("007")).toEqual(ok("7"));
  expect(parseCueNumber("5.10")).toEqual(ok("5.10"));
  expect(parseCueNumber("0")).toEqual(ok("0"));
  expect(parseCueNumber("000")).toEqual(ok("0"));
  expect(parseCueNumber("99999.999")).toEqual(ok("99999.999"));
  for (const text of ["5.", ".5", "a", "1.2345", "100000", "-1", "1e3", "1 2", "1,5"]) {
    expect(parseCueNumber(text), text).toEqual(bad("format"));
  }
});

test("N+S asks for renumbering", () => {
  expect(parseRenumber("10+1")).toEqual({ start: "10", step: "1" });
  expect(parseRenumber("1.5+0.5")).toEqual({ start: "1.5", step: "0.5" });
  expect(parseRenumber(" 10 + 1 ")).toEqual({ start: "10", step: "1" });
  expect(parseRenumber("010+01")).toEqual({ start: "10", step: "1" });
  for (const text of ["10", "10+", "+1", "10+0", "10+0.0", "10+a", "10+1+1", "", "+"]) {
    expect(parseRenumber(text), text).toBeNull();
  }
});

test("a number series is exact in decimals", () => {
  expect(numberSeries("10", "1", 3)).toEqual(["10", "11", "12"]);
  expect(numberSeries("1", "0.1", 12)).toEqual([
    "1",
    "1.1",
    "1.2",
    "1.3",
    "1.4",
    "1.5",
    "1.6",
    "1.7",
    "1.8",
    "1.9",
    "2",
    "2.1",
  ]);
  expect(numberSeries("9.8", "0.1", 3)).toEqual(["9.8", "9.9", "10"]);
  expect(numberSeries("1.5", "0.25", 3)).toEqual(["1.5", "1.75", "2"]);
  expect(numberSeries("5", "1", 0)).toEqual([]);
});

test("fade text reads as up, up/down, or to the next cue", () => {
  expect(parseFade("")).toEqual(ok(NO_FADE));
  expect(parseFade("  ")).toEqual(ok(NO_FADE));
  expect(parseFade("2")).toEqual(ok(fade(2, null)));
  expect(parseFade("1/2")).toEqual(ok(fade(1, 2)));
  expect(parseFade("/2")).toEqual(ok(fade(null, 2)));
  expect(parseFade("1.5/0")).toEqual(ok(fade(1.5, 0)));
  expect(parseFade("1,5")).toEqual(ok(fade(1.5, null)));
  expect(parseFade(" 1 / 2 ")).toEqual(ok(fade(1, 2)));
  expect(parseFade("3600")).toEqual(ok(fade(3600, null)));
  expect(parseFade("+")).toEqual(ok(fade(null, null, true)));
  for (const text of ["abc", "1/2/3", "1e3", "+1", "-1", "/", "1 2"]) {
    expect(parseFade(text), text).toEqual(bad("format"));
  }
  for (const text of ["3601", "1/3601", "3600.5"]) {
    expect(parseFade(text), text).toEqual(bad("range"));
  }
});

test("fade text round-trips", () => {
  expect(formatFade(fade(2, null))).toBe("2");
  expect(formatFade(fade(1, 2))).toBe("1/2");
  expect(formatFade(fade(null, 2))).toBe("/2");
  expect(formatFade(fade(null, null, true))).toBe("+");
  expect(formatFade(NO_FADE)).toBe("");
  for (const value of [fade(2, null), fade(1, 2), fade(null, 2), fade(1.5, 0), NO_FADE]) {
    expect(parseFade(formatFade(value))).toEqual(ok(value));
  }
  expect(parseFade(formatFade(fade(null, null, true)))).toEqual(ok(fade(null, null, true)));
});

test("seconds are written without padding", () => {
  expect(formatSeconds(2)).toBe("2");
  expect(formatSeconds(1.5)).toBe("1.5");
  expect(formatSeconds(0.25)).toBe("0.25");
  expect(formatSeconds(0.1 + 0.2)).toBe("0.3");
});

test("search text is folded: no case, no accents, đ as d", () => {
  expect(foldText("Đạo CỤ")).toBe("dao cu");
  expect(foldText("\u0110ÈN đỏ")).toBe("den do");
});
