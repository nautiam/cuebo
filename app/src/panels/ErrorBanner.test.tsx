import { act, screen } from "@testing-library/react";
import { expect, test } from "vitest";
import { useSession } from "../project/session";
import { startApp } from "../test/app";

test("an info notice shows its message with the values filled in, and can be dismissed", async () => {
  const { user } = await startApp();
  act(() =>
    useSession.setState({
      notice: { kind: "info", key: "tracks.skipped", values: { count: 2 } },
    }),
  );
  expect(screen.getByRole("status").textContent).toContain(
    "2 files were skipped because they are not audio.",
  );
  await user.click(screen.getByRole("button", { name: "Dismiss" }));
  expect(screen.queryByRole("status")).toBeNull();
});
