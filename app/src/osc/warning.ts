import type { OscSettings, ProjectDocument } from "../backend/port";

/**
 * The names of the destinations a project would send to, or null when it would send nothing:
 * Send OSC is off, there is nowhere to send, or no cue or type has a message.
 */
export function oscDestinationsOf(doc: ProjectDocument, osc: OscSettings): string | null {
  if (!osc.send || osc.destinations.length === 0) return null;
  const has = (text: string) => text.trim() !== "";
  const messages =
    doc.cues.some((cue) => has(cue.osc)) || doc.cueTypes.some((type) => has(type.osc));
  return messages ? osc.destinations.map((one) => one.name).join(", ") : null;
}
