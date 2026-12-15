import { isTauri } from "@tauri-apps/api/core";
import { MemoryBackend } from "./memory";
import type { Backend } from "./port";
import { TauriBackend } from "./tauri";

let backend: Backend | null = null;

/** The desktop shell when there is one; in a plain browser, a stand-in that keeps nothing. */
export function getBackend(): Backend {
  backend ??= isTauri() ? new TauriBackend() : new MemoryBackend();
  return backend;
}
