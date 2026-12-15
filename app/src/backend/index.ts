import { MemoryBackend } from "./memory";
import type { Backend } from "./port";

let backend: Backend | null = null;

export function getBackend(): Backend {
  backend ??= new MemoryBackend();
  return backend;
}
