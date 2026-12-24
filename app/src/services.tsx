import { createContext, useContext } from "react";
import type { Backend, Language } from "./backend/port";
import { useCueSession } from "./cues/session";
import { newProject } from "./document/defaults";
import { useDocument } from "./document/store";
import { initI18n, resolveLanguage } from "./i18n";
import { initLoopState } from "./osc/loopState";
import { initStatus } from "./osc/status";
import { closeDialogs } from "./panels/ui";
import { createBackups } from "./project/backup";
import { initFileVersions } from "./project/fileVersions";
import { createLifecycle, type Lifecycle } from "./project/lifecycle";
import { initMediaCache } from "./project/mediaCache";
import { useSession } from "./project/session";
import { initSettings } from "./settings/store";
import { initShowMode } from "./show/wiring";
import { initEngineStatus } from "./transport/engineStatus";
import { initLoops } from "./transport/loop";
import { createMockTransport } from "./transport/mock";
import type { Transport } from "./transport/port";
import { resetLiveVolume } from "./transport/volume";

export interface Services {
  backend: Backend;
  lifecycle: Lifecycle;
  backups: ReturnType<typeof createBackups>;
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
  initMediaCache(backend, transport);
  useDocument.getState().reset(
    newProject(() => crypto.randomUUID()),
    true,
  );
  useSession.setState({
    screen: "start",
    path: null,
    backupOf: null,
    backupBase: null,
    backupProblem: null,
    unverifiedPaths: [],
    notice: null,
    unsaved: null,
  });
  closeDialogs();
  useCueSession.setState({ solo: null, editing: null, search: null });
  resetLiveVolume();
  const lifecycle = createLifecycle(backend);
  const backups = createBackups(backend);
  const stopLifecycle = lifecycle.start();
  const stopBackups = backups.start();
  const stopEngineStatus = initEngineStatus(backend.audio);
  const stopFileVersions = initFileVersions(transport);
  const stopShowMode = initShowMode(transport);
  const stopLoops = initLoops(transport, backend.audio);
  const stopLoopState = initLoopState(transport, backend.audio);
  const stopStatus = initStatus(transport, backend.audio);
  stopPrevious = () => {
    stopLifecycle();
    stopBackups();
    stopEngineStatus();
    stopFileVersions();
    stopShowMode();
    stopLoops();
    stopLoopState();
    stopStatus();
  };
  return { backend, lifecycle, backups, transport };
}
