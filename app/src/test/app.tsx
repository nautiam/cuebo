import { act, render } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { App } from "../App";
import { MemoryBackend } from "../backend/memory";
import type { Language, ProjectDocument } from "../backend/port";
import { newProject } from "../document/defaults";
import { addTrack } from "../document/tracks";
import { boot } from "../services";
import type { Transport } from "../transport/port";

/** Boots the whole app against an in-memory backend and renders it. */
export async function startApp(
  backend = new MemoryBackend(),
  language: Language = "en",
  transport?: Transport,
) {
  const services = await boot(backend, language, transport);
  // No pause between keys: a test that timed out cannot then type into the next test's field.
  const user = userEvent.setup({ delay: null });
  const view = render(<App services={services} />);
  return { backend, services, user, view };
}

/** Starts the app with `doc` already open from /shows/a.cuebo. */
export async function openApp(
  doc: ProjectDocument,
  backend = new MemoryBackend(),
  transport?: Transport,
) {
  backend.seedProject("/shows/a.cuebo", doc);
  const app = await startApp(backend, "en", transport);
  await act(() => app.services.lifecycle.openProject("/shows/a.cuebo"));
  return app;
}

export function sampleProject(mediaPaths: (string | null)[] = []): ProjectDocument {
  let n = 0;
  const newId = () => `id-${++n}`;
  let doc = newProject(newId);
  for (const mediaPath of mediaPaths) {
    doc = addTrack(doc, { mediaPath, frameRate: "30", preRollSeconds: 0 }, newId);
  }
  return doc;
}
