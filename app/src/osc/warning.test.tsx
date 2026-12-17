import { screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { MemoryBackend } from "../backend/memory";
import { DEFAULT_SETTINGS, type OscDestination, type ProjectDocument } from "../backend/port";
import { useSession } from "../project/session";
import { openApp, sampleProject } from "../test/app";
import { cueOf } from "../test/cues";

class FakeResizeObserver {
  observe() {}
  unobserve() {}
  disconnect() {}
}

beforeEach(() => {
  vi.stubGlobal("ResizeObserver", FakeResizeObserver);
});

const to = (name: string): OscDestination => ({
  name,
  host: "10.0.0.9",
  port: 53000,
  interface: null,
  offsetMs: 0,
});

function project(more: (doc: ProjectDocument) => ProjectDocument = (doc) => doc): ProjectDocument {
  const base = sampleProject(["/m/a.wav"]);
  return more({ ...base, cues: [cueOf(base, "a", 30)] });
}

async function open(doc: ProjectDocument, send: boolean, names = ["QLab", "Eos"]) {
  const backend = new MemoryBackend();
  await backend.saveSettings({
    ...structuredClone(DEFAULT_SETTINGS),
    osc: { ...structuredClone(DEFAULT_SETTINGS.osc), send, destinations: names.map(to) },
  });
  return openApp(doc, backend);
}

test("a project with a message in a cue says where it sends, when Send OSC is on", async () => {
  await open(
    project((d) => ({ ...d, cues: d.cues.map((cue) => ({ ...cue, osc: "/go" })) })),
    true,
  );
  expect(useSession.getState().notice).toEqual({
    kind: "info",
    key: "osc.sendsTo",
    values: { names: "QLab, Eos" },
  });
  expect((await screen.findByRole("status")).textContent).toContain(
    "This project sends OSC to QLab, Eos",
  );
});

test("a message in a cue type is as good as one in a cue", async () => {
  await open(
    project((d) => ({
      ...d,
      cueTypes: d.cueTypes.map((type, i) => (i === 0 ? { ...type, osc: "/type" } : type)),
    })),
    true,
    ["QLab"],
  );
  expect(useSession.getState().notice).toMatchObject({
    key: "osc.sendsTo",
    values: { names: "QLab" },
  });
});

test("nothing is said when Send OSC is off", async () => {
  await open(
    project((d) => ({ ...d, cues: d.cues.map((cue) => ({ ...cue, osc: "/go" })) })),
    false,
  );
  expect(useSession.getState().notice).toBeNull();
});

test("nothing is said when no message is in the project", async () => {
  await open(project(), true);
  expect(useSession.getState().notice).toBeNull();
});

test("nothing is said when there is nowhere to send", async () => {
  await open(
    project((d) => ({ ...d, cues: d.cues.map((cue) => ({ ...cue, osc: "/go" })) })),
    true,
    [],
  );
  expect(useSession.getState().notice).toBeNull();
});

test("a message that is empty or blank is no message", async () => {
  await open(
    project((d) => ({ ...d, cues: d.cues.map((cue) => ({ ...cue, osc: "   " })) })),
    true,
  );
  expect(useSession.getState().notice).toBeNull();
});
