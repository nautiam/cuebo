import { expect, test } from "vitest";
import { cornerLogoBox } from "./cornerLogo";

test("at 1920×1080 the logo is 44 px high, 5 % in from the right and from the top", () => {
  const box = cornerLogoBox(1920, 1080);
  expect(box.right).toBe(96);
  expect(box.top).toBe(54);
  expect(box.height).toBe(44);
  expect(box.width).toBeCloseTo((44 * 573.3) / 176, 6);
});

test("at 1280×720 it keeps the same share of the window", () => {
  const box = cornerLogoBox(1280, 720);
  expect(box.right).toBe(64);
  expect(box.top).toBe(36);
  expect(box.height).toBeCloseTo((720 * 44) / 1080, 6);
  expect(box.width / box.height).toBeCloseTo(573.3 / 176, 6);
});
