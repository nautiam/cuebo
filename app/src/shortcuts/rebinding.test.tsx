import { act, screen, waitFor } from "@testing-library/react";
import { expect, test } from "vitest";
import { MemoryBackend } from "../backend/memory";
import type { MediaAnalysis } from "../backend/port";
import { useDocument } from "../document/store";
import { updateSection } from "../settings/store";
import { openApp, sampleProject } from "../test/app";

function silence(sampleRate: number, seconds: number): MediaAnalysis {
  const buckets = Math.ceil((sampleRate * seconds) / 256);
  return {
    sampleRate,
    channels: 2,
    frames: sampleRate * seconds,
    framesPerBucket: 256,
    min: new Float32Array(buckets),
    max: new Float32Array(buckets),
    ltcHint: null,
  };
}

async function open() {
  const backend = new MemoryBackend();
  backend.seedMedia("/music/song.wav", silence(48000, 60));
  const app = await openApp(sampleProject(["/music/song.wav"]), backend);
  await waitFor(() => expect(app.services.transport.getState().trackId).not.toBeNull());
  await screen.findByTestId("timeline-wave");
  return app;
}

test("a rebound key works without restarting, and the old key no longer does", async () => {
  const app = await open();
  const { transport } = app.services;
  await act(() => updateSection("shortcuts", { bindings: { playPause: "P" } }));
  // Focus starts on New Track, where an unbound Space would press the button.
  act(() => (document.activeElement as HTMLElement | null)?.blur());
  await app.user.keyboard(" ");
  expect(transport.getState().status).not.toBe("playing");
  await app.user.keyboard("p");
  expect(transport.getState().status).toBe("playing");
  await app.user.keyboard("p");
  expect(transport.getState().status).not.toBe("playing");
  await act(() => updateSection("shortcuts", { bindings: {} }));
  await app.user.keyboard(" ");
  expect(transport.getState().status).toBe("playing");
  await app.user.keyboard("p");
  expect(transport.getState().status).toBe("playing");
});

test("a rebound skip key moves the playhead by the step, with its Shift variant", async () => {
  const app = await open();
  const { transport } = app.services;
  await act(() => updateSection("shortcuts", { bindings: { skipForward: "J" } }));
  const at = () => transport.getState().positionSamples;
  const start = at();
  await app.user.keyboard("ArrowRight".replace("ArrowRight", "{ArrowRight}"));
  expect(at()).toBe(start);
  await app.user.keyboard("j");
  expect(at()).toBe(start + 1600);
  await app.user.keyboard("{Shift>}j{/Shift}");
  expect(at()).toBe(start + 1600 + 16000);
});

test("a step size from the settings applies to the rebound key at once", async () => {
  const app = await open();
  const { transport } = app.services;
  await act(() =>
    updateSection("shortcuts", {
      bindings: { skipForward: "J" },
      nudge: {
        small: { amount: 3, unit: "frames" },
        medium: { amount: 10, unit: "frames" },
        large: { amount: 5, unit: "seconds" },
      },
    }),
  );
  const start = transport.getState().positionSamples;
  await app.user.keyboard("j");
  expect(transport.getState().positionSamples).toBe(start + 3 * 1600);
});

test("typing a rebound key in a text field does not run it", async () => {
  const app = await open();
  const { transport } = app.services;
  await act(() => updateSection("shortcuts", { bindings: { playPause: "P" } }));
  const field = document.createElement("input");
  document.body.append(field);
  field.focus();
  await app.user.keyboard("p");
  expect(field.value).toBe("p");
  expect(transport.getState().status).not.toBe("playing");
  field.remove();
});

test("a slot whose key was removed does nothing when its old key is pressed", async () => {
  const app = await open();
  await act(() => updateSection("shortcuts", { bindings: { dropCue1: null } }));
  await app.user.keyboard("1");
  expect(useDocument.getState().document.cues).toHaveLength(0);
  await app.user.keyboard("2");
  expect(useDocument.getState().document.cues).toHaveLength(1);
});

test("the macOS menu shows each item's key, and follows a key changed or taken off", async () => {
  const app = await open();
  const last = () =>
    Object.fromEntries(
      (app.backend.menuKeys.at(-1) ?? []).map((item) => [item.id, item.accelerator]),
    );
  await waitFor(() => expect(last().toggleLineUp).toBe("CmdOrCtrl+L"));
  expect(last()).toMatchObject({ importCues: "CmdOrCtrl+Shift+I", toggleVideoWindow: null });
  const calls = app.backend.menuKeys.length;
  await act(() =>
    updateSection("shortcuts", { bindings: { toggleLineUp: "Mod+K", toggleVideoWindow: "V" } }),
  );
  expect(last()).toMatchObject({ toggleLineUp: "CmdOrCtrl+K", toggleVideoWindow: "V" });
  expect(app.backend.menuKeys.length).toBe(calls + 1);
  await act(() =>
    updateSection("shortcuts", { bindings: { toggleLineUp: null, toggleVideoWindow: "," } }),
  );
  expect(last()).toMatchObject({ toggleLineUp: null, toggleVideoWindow: null });
  // A change elsewhere in the settings sends nothing again.
  await act(() => updateSection("cues", { labelOnCreate: true }));
  expect(app.backend.menuKeys.length).toBe(calls + 2);
});
