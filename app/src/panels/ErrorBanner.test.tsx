import { act, screen, within } from "@testing-library/react";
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

test("a backup problem shows beside another notice, and is dismissed on its own", async () => {
  const { user } = await startApp();
  act(() =>
    useSession.setState({
      notice: { kind: "info", key: "tracks.skipped", values: { count: 2 } },
      backupProblem: { code: "io", message: "disk is full" },
    }),
  );
  expect(screen.getByRole("status").textContent).toContain("2 files were skipped");
  const alert = screen.getByRole("alert");
  expect(alert.textContent).toContain("The project could not be backed up");
  expect(alert.textContent).toContain("disk is full");
  await user.click(within(alert).getByRole("button", { name: "Dismiss" }));
  expect(screen.queryByRole("alert")).toBeNull();
  expect(screen.getByRole("status")).toBeTruthy();
  expect(useSession.getState().backupProblem).toBeNull();
});
