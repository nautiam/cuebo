import type { Backend } from "../backend/port";
import { rereads } from "../project/mediaCache";
import { createEngineTransport } from "./engine";
import { createMockTransport } from "./mock";
import type { Transport } from "./port";

/** The engine's transport when the backend has an engine; a silent clock otherwise. */
export function createTransport(backend: Backend, now: () => number): Transport & { tick(): void } {
  return backend.audio
    ? createEngineTransport(backend.audio, now, rereads)
    : createMockTransport(now);
}
