import { createContext, useContext } from "react";
import type { Backend, Language } from "./backend/port";
import { useCueSession } from "./cues/session";
import { newProject } from "./document/defaults";
import { useDocument } from "./document/store";
import { initI18n, resolveLanguage } from "./i18n";
import { closeDialogs } from "./panels/ui";
import { createLifecycle, type Lifecycle } from "./project/lifecycle";
import { initMediaCache } from "./project/mediaCache";
import { useSession } from "./project/session";
import { initSettings } from "./settings/store";
import { createMockTransport } from "./transport/mock";
import type { Transport } from "./transport/port";

export interface Services {
  backend: Backend;
  lifecycle: Lifecycle;
  transport: Transport;
}

const ServicesContext = createContext<Services | null>(null);
export const ServicesProvider = ServicesContext.Provider;

export function useServices(): Services {
  const services = useContext(ServicesContext);
  if (!services) throw new Error("ServicesProvider is missing");
  return services;
}

let stopPrevious: (() => void) | null = null;

/** Loads settings, picks the language and wires the stores to `backend`. */
export async function boot(
  backend: Backend,
  language?: Language,
  transport: Transport = createMockTransport(() => performance.now()),
): Promise<Services> {
  stopPrevious?.();
  const settings = await initSettings(backend);
  initI18n(language ?? resolveLanguage(settings.language, navigator.language));
  initMediaCache(backend);
  useDocument.getState().reset(
    newProject(() => crypto.randomUUID()),
    true,
  );
  useSession.setState({
    screen: "start",
    path: null,
    unverifiedPaths: [],
    notice: null,
    unsaved: null,
  });
  closeDialogs();
  useCueSession.setState({ solo: null, editing: null });
  const lifecycle = createLifecycle(backend);
  stopPrevious = lifecycle.start();
  return { backend, lifecycle, transport };
}
