import { afterEach, expect, test, vi } from "vitest";
import { MemoryBackend } from "../backend/memory";
import { installPageErrorLog } from "./pageErrors";

let uninstall = () => {};

afterEach(() => uninstall());

function install(backend = new MemoryBackend()) {
  uninstall = installPageErrorLog(backend, window);
  return backend;
}

test("an uncaught error goes to the log with its stack", () => {
  const backend = install();
  const error = new TypeError("x is undefined");
  error.stack = "TypeError: x is undefined\n    at render (index.js:1:2)";
  window.dispatchEvent(new ErrorEvent("error", { message: "Uncaught TypeError", error }));
  expect(backend.pageErrors).toStrictEqual([
    {
      message: "TypeError: x is undefined",
      stack: "TypeError: x is undefined\n    at render (index.js:1:2)",
    },
  ]);
});

test("an error event without an error object still says its message", () => {
  const backend = install();
  window.dispatchEvent(new ErrorEvent("error", { message: "Script error." }));
  expect(backend.pageErrors).toStrictEqual([{ message: "Script error.", stack: undefined }]);
});

test("an unhandled rejection goes to the log, whatever it was rejected with", () => {
  const backend = install();
  const rejected = (reason: unknown) => {
    const event = new Event("unhandledrejection") as Event & { reason?: unknown };
    event.reason = reason;
    window.dispatchEvent(event);
  };
  const error = new Error("no file");
  error.stack = "Error: no file\n    at open (a.js:3:4)";
  rejected(error);
  rejected({ code: "io", message: "disk gone" });
  rejected("plain words");
  expect(backend.pageErrors).toStrictEqual([
    {
      message: "Unhandled rejection: Error: no file",
      stack: "Error: no file\n    at open (a.js:3:4)",
    },
    { message: "Unhandled rejection: io: disk gone", stack: undefined },
    { message: "Unhandled rejection: plain words", stack: undefined },
  ]);
});

test("a log call that fails is not logged in turn", async () => {
  const backend = new MemoryBackend();
  const log = vi.spyOn(backend, "logPageError").mockRejectedValue(new Error("no shell"));
  install(backend);
  window.dispatchEvent(new ErrorEvent("error", { message: "first" }));
  await Promise.resolve();
  await new Promise((resolve) => setTimeout(resolve, 0));
  expect(log).toHaveBeenCalledTimes(1);
});

test("once uninstalled, nothing more is sent", () => {
  const backend = install();
  uninstall();
  window.dispatchEvent(new ErrorEvent("error", { message: "after" }));
  expect(backend.pageErrors).toStrictEqual([]);
});
