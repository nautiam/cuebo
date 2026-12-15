import { screen } from "@testing-library/react";
import { expect, test } from "vitest";
import { startApp } from "./test/app";

test("renders the six layout regions", async () => {
  const { user } = await startApp();
  await user.click(screen.getByRole("button", { name: "New Project" }));
  for (const id of [
    "track-panel",
    "cue-type-bar",
    "timeline",
    "lower-panel",
    "side-panel",
    "transport-bar",
  ]) {
    expect(screen.getByTestId(id)).toBeTruthy();
  }
});
