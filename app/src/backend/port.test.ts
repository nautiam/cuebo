import { expect, test } from "vitest";
import { type BackendErrorCode, errorDetail, joinPath } from "./port";

test("joinPath follows the folder's separator", () => {
  expect(joinPath("C:\\out", "a.csv")).toBe("C:\\out\\a.csv");
  expect(joinPath("C:\\out\\", "a.csv")).toBe("C:\\out\\a.csv");
  expect(joinPath("/out", "a.csv")).toBe("/out/a.csv");
  expect(joinPath("/out/", "a.csv")).toBe("/out/a.csv");
});

test.each<[BackendErrorCode, boolean]>([
  ["io", true],
  ["invalid", true],
  ["decode", true],
  ["unsupportedMedia", true],
  ["notAProject", false],
  ["newerVersion", false],
  ["notATemplate", false],
  ["tooLarge", false],
  ["notText", false],
  ["invalidName", false],
  ["exists", false],
  ["cancelled", false],
])("errorDetail for %s keeps the backend message: %s", (code, kept) => {
  expect(errorDetail({ code, message: "raw text" })).toBe(kept ? "raw text" : "");
});

test("errorDetail trims the message and gives nothing for a blank one", () => {
  expect(errorDetail({ code: "io", message: "  denied \n" })).toBe("denied");
  expect(errorDetail({ code: "io", message: "  \n" })).toBe("");
});
