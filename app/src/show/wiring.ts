import { endEdit, useCueSession } from "../cues/session";
import { closeDialogs } from "../panels/ui";
import type { Transport } from "../transport/port";
import { resetShowMode, useShowMode, watchPlayback } from "./showMode";

/** Starts out off, knows when a song is playing, and clears edits that are open when it turns on. */
export function initShowMode(transport: Transport): () => void {
  resetShowMode();
  const stopWatching = watchPlayback(() =>
    ["playing", "starting"].includes(transport.getState().status),
  );
  const stopOpening = useShowMode.subscribe((state, before) => {
    if (!state.on || before.on) return;
    if (useCueSession.getState().editing) endEdit({ transport });
    closeDialogs();
  });
  return () => {
    stopWatching();
    stopOpening();
    resetShowMode();
  };
}
