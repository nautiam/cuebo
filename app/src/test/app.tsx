import { render } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { App } from "../App";
import { MemoryBackend } from "../backend/memory";
import type { Language, ProjectDocument } from "../backend/port";
import { newProject } from "../document/defaults";
import { addTrack } from "../document/tracks";
import { boot } from "../services";

/** Boots the whole app against an in-memory backend and renders it. */
export async function startApp(backend = new MemoryBackend(), language: Language = "en") {
  const services = await boot(backend, language);
  const user = userEvent.setup();
  const view = render(<App services={services} />);
  return { backend, services, user, view };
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
