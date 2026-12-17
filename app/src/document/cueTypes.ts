import { fitsCell } from "../osc/syntax";
import { CUE_TYPE_COLORS } from "./defaults";
import type { CueType, ProjectDocument } from "./model";

export const CUE_TYPE_NAME_MAX = 40;
export type NameProblem = "empty" | "tooLong" | "duplicate";

const sameName = (a: string, b: string) => a.trim().toLowerCase() === b.trim().toLowerCase();
const COLOR = /^#[0-9a-fA-F]{6}$/;

export function findCueTypeByName(doc: ProjectDocument, name: string): CueType | undefined {
  return doc.cueTypes.find((type) => sameName(type.name, name));
}

export function checkNameAmong(
  types: readonly CueType[],
  name: string,
  exceptId?: string,
): NameProblem | null {
  const trimmed = name.trim();
  if (trimmed === "") return "empty";
  if ([...trimmed].length > CUE_TYPE_NAME_MAX) return "tooLong";
  const other = types.some((type) => type.id !== exceptId && sameName(type.name, trimmed));
  return other ? "duplicate" : null;
}

export function checkCueTypeName(
  doc: ProjectDocument,
  name: string,
  exceptId?: string,
): NameProblem | null {
  return checkNameAmong(doc.cueTypes, name, exceptId);
}

export function nextCueTypeColor(doc: ProjectDocument): string {
  const used = new Set(doc.cueTypes.map((type) => type.color.toUpperCase()));
  const free = CUE_TYPE_COLORS.find((color) => !used.has(color.toUpperCase()));
  return free ?? CUE_TYPE_COLORS[doc.cueTypes.length % CUE_TYPE_COLORS.length] ?? "#B8C0CC";
}

function withType(
  doc: ProjectDocument,
  name: string,
  color: string,
  id: string,
  osc = "",
): ProjectDocument {
  const type: CueType = { id, name: name.trim(), color, hidden: false, locked: false, osc };
  return { ...doc, cueTypes: [...doc.cueTypes, type] };
}

export function addCueType(
  doc: ProjectDocument,
  name: string,
  newId: () => string,
): ProjectDocument {
  if (checkCueTypeName(doc, name) !== null) return doc;
  return withType(doc, name, nextCueTypeColor(doc), newId());
}

function updateType(
  doc: ProjectDocument,
  id: string,
  change: (type: CueType) => CueType,
): ProjectDocument {
  const current = doc.cueTypes.find((type) => type.id === id);
  if (!current) return doc;
  const next = change(current);
  if (next === current) return doc;
  return { ...doc, cueTypes: doc.cueTypes.map((type) => (type.id === id ? next : type)) };
}

export function renameCueType(doc: ProjectDocument, id: string, name: string): ProjectDocument {
  if (checkCueTypeName(doc, name, id) !== null) return doc;
  const trimmed = name.trim();
  return updateType(doc, id, (type) => (type.name === trimmed ? type : { ...type, name: trimmed }));
}

export function setCueTypeColor(doc: ProjectDocument, id: string, color: string): ProjectDocument {
  if (!COLOR.test(color)) return doc;
  return updateType(doc, id, (type) => (type.color === color ? type : { ...type, color }));
}

export function setCueTypeLocked(
  doc: ProjectDocument,
  id: string,
  locked: boolean,
): ProjectDocument {
  return updateType(doc, id, (type) => (type.locked === locked ? type : { ...type, locked }));
}

/** The message cues of the type send when their own is empty. Too long a text is refused. */
export function setCueTypeOsc(doc: ProjectDocument, id: string, text: string): ProjectDocument {
  if (!fitsCell(text)) return doc;
  return updateType(doc, id, (type) => (type.osc === text ? type : { ...type, osc: text }));
}

export function moveCueType(doc: ProjectDocument, id: string, toIndex: number): ProjectDocument {
  const from = doc.cueTypes.findIndex((type) => type.id === id);
  const moved = doc.cueTypes[from];
  if (!moved) return doc;
  const to = Math.max(0, Math.min(toIndex, doc.cueTypes.length - 1));
  if (to === from) return doc;
  const cueTypes = doc.cueTypes.filter((type) => type.id !== id);
  cueTypes.splice(to, 0, moved);
  return { ...doc, cueTypes };
}

export function removeCueType(doc: ProjectDocument, id: string): ProjectDocument {
  const type = doc.cueTypes.find((candidate) => candidate.id === id);
  if (!type || type.locked) return doc;
  return {
    ...doc,
    tracks: doc.tracks.some((track) => track.hiddenCueTypes.includes(id))
      ? doc.tracks.map((track) => ({
          ...track,
          hiddenCueTypes: track.hiddenCueTypes.filter((other) => other !== id),
        }))
      : doc.tracks,
    cueTypes: doc.cueTypes.filter((type) => type.id !== id),
    cues: doc.cues.filter((cue) => cue.typeId !== id),
  };
}

export function addTemplateTypes(
  doc: ProjectDocument,
  types: readonly { name: string; color: string; osc?: string }[],
  newId: () => string,
): { doc: ProjectDocument; added: number } {
  let next = doc;
  let added = 0;
  for (const type of types) {
    if (checkCueTypeName(next, type.name) !== null) continue;
    const color = COLOR.test(type.color) ? type.color : nextCueTypeColor(next);
    const osc = type.osc !== undefined && fitsCell(type.osc) ? type.osc : "";
    next = withType(next, type.name, color, newId(), osc);
    added += 1;
  }
  return { doc: next, added };
}
