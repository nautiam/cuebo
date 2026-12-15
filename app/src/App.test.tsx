import { render, screen } from "@testing-library/react";
import { expect, test } from "vitest";
import { App } from "./App";
import { initI18n } from "./i18n";

test("renders the six layout regions", () => {
  initI18n("en");
  render(<App />);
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
