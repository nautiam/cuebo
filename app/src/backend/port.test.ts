import { expect, test } from "vitest";
import { joinPath } from "./port";

test("joinPath follows the folder's separator", () => {
  expect(joinPath("C:\\out", "a.csv")).toBe("C:\\out\\a.csv");
  expect(joinPath("C:\\out\\", "a.csv")).toBe("C:\\out\\a.csv");
  expect(joinPath("/out", "a.csv")).toBe("/out/a.csv");
  expect(joinPath("/out/", "a.csv")).toBe("/out/a.csv");
});
