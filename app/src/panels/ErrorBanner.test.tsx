import { act, render, screen, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { useSession } from "../project/session";
import { ServicesProvider } from "../services";
import { startApp } from "../test/app";
import { ErrorBanner } from "./ErrorBanner";

afterEach(() => {
  vi.useRealTimers();
});

const info = (count: number) =>
  ({ kind: "info", key: "tracks.skipped", values: { count } }) as const;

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

test("an info notice goes away by itself after 8 seconds", async () => {
  await startApp();
  vi.useFakeTimers();
  act(() => useSession.setState({ notice: info(2) }));
  act(() => vi.advanceTimersByTime(7_999));
  expect(screen.getByRole("status")).toBeTruthy();
  act(() => vi.advanceTimersByTime(1));
  expect(screen.queryByRole("status")).toBeNull();
  expect(useSession.getState().notice).toBeNull();
});

test("an error and a backup problem stay until they are dismissed", async () => {
  await startApp();
  vi.useFakeTimers();
  act(() =>
    useSession.setState({
      notice: {
        kind: "save",
        name: "Show",
        path: "/shows/Show.cuebo",
        error: { code: "io", message: "disk is full" },
      },
      backupProblem: { code: "io", message: "read-only" },
    }),
  );
  act(() => vi.advanceTimersByTime(60_000));
  expect(screen.getAllByRole("alert")).toHaveLength(2);
});

test("a second info notice starts the 8 seconds again", async () => {
  await startApp();
  vi.useFakeTimers();
  act(() => useSession.setState({ notice: info(2) }));
  act(() => vi.advanceTimersByTime(5_000));
  act(() => useSession.setState({ notice: info(3) }));
  act(() => vi.advanceTimersByTime(7_999));
  expect(screen.getByRole("status").textContent).toContain("3 files were skipped");
  act(() => vi.advanceTimersByTime(1));
  expect(screen.queryByRole("status")).toBeNull();
});

test("an unmounted banner leaves no timer behind", async () => {
  const { services, view } = await startApp();
  view.unmount();
  vi.useFakeTimers();
  const before = vi.getTimerCount();
  const banner = render(
    <ServicesProvider value={services}>
      <ErrorBanner />
    </ServicesProvider>,
  );
  act(() => useSession.setState({ notice: info(2) }));
  expect(vi.getTimerCount()).toBe(before + 1);
  banner.unmount();
  expect(vi.getTimerCount()).toBe(before);
});
