import { hiddenTypeIds, isShown } from "./cueQueries";
import type { CueTypeVisibility, ProjectDocument, Track } from "./model";

/** `ids` without doubles or ids that are not types, in the order of `cueTypes`. */
function inTypeOrder(doc: ProjectDocument, ids: Iterable<string>): string[] {
  const wanted = new Set(ids);
  return doc.cueTypes.filter((type) => wanted.has(type.id)).map((type) => type.id);
}

const same = (a: readonly string[], b: readonly string[]) =>
  a.length === b.length && a.every((id, index) => id === b[index]);

function withHidden(doc: ProjectDocument, track: Track, ids: Iterable<string>): Track {
  const hiddenCueTypes = inTypeOrder(doc, ids);
  return same(hiddenCueTypes, track.hiddenCueTypes) ? track : { ...track, hiddenCueTypes };
}

function mapTracks(doc: ProjectDocument, change: (track: Track) => Track): ProjectDocument {
  const tracks = doc.tracks.map(change);
  return tracks.every((track, index) => track === doc.tracks[index]) ? doc : { ...doc, tracks };
}

/** Project wide: each type is hidden when `hidden` has it. */
function withTypesHidden(doc: ProjectDocument, hidden: ReadonlySet<string>): ProjectDocument {
  const was = new Set(hiddenTypeIds({ ...doc, cueTypeVisibility: "project" }, null));
  const cueTypes = doc.cueTypes.map((type) =>
    was.has(type.id) === hidden.has(type.id) ? type : { ...type, hidden: hidden.has(type.id) },
  );
  return cueTypes.every((type, index) => type === doc.cueTypes[index]) ? doc : { ...doc, cueTypes };
}

/** Fills what a document from before version 7 lacks, as the shell reads such a file. */
export function withVisibilityFields(doc: ProjectDocument): ProjectDocument {
  const whole = doc.cueTypeVisibility !== undefined && doc.tracks.every((t) => t.hiddenCueTypes);
  if (whole) return doc;
  return {
    ...doc,
    cueTypeVisibility: doc.cueTypeVisibility ?? "project",
    tracks: doc.tracks.map((track) => ({ ...track, hiddenCueTypes: track.hiddenCueTypes ?? [] })),
  };
}

/** The tracks' hidden lists as the shell keeps them. */
export function tidyVisibility(doc: ProjectDocument): ProjectDocument {
  return mapTracks(doc, (track) => withHidden(doc, track, track.hiddenCueTypes));
}

/** Per track it changes only `trackId`, and nothing without a track; project wide, every track. */
export function setCueTypeShown(
  doc: ProjectDocument,
  trackId: string | null,
  typeId: string,
  shown: boolean,
): ProjectDocument {
  if (!doc.cueTypes.some((type) => type.id === typeId)) return doc;
  if (doc.cueTypeVisibility === "project") {
    const hidden = new Set(hiddenTypeIds(doc, null));
    if (shown) hidden.delete(typeId);
    else hidden.add(typeId);
    return withTypesHidden(doc, hidden);
  }
  return mapTracks(doc, (track) => {
    if (track.id !== trackId) return track;
    const rest = track.hiddenCueTypes.filter((id) => id !== typeId);
    return withHidden(doc, track, shown ? rest : [...rest, typeId]);
  });
}

/** Either way what shows somewhere still shows there. */
export function setCueTypeVisibility(
  doc: ProjectDocument,
  mode: CueTypeVisibility,
): ProjectDocument {
  if (doc.cueTypeVisibility === mode) return doc;
  if (mode === "perTrack") {
    const hidden = hiddenTypeIds(doc, null);
    return {
      ...mapTracks(doc, (track) => withHidden(doc, track, hidden)),
      cueTypeVisibility: mode,
    };
  }
  const everywhere = doc.cueTypes.filter(
    (type) =>
      doc.tracks.length > 0 && doc.tracks.every((track) => !isShown(doc, track.id, type.id)),
  );
  const hidden = new Set(everywhere.map((type) => type.id));
  return { ...withTypesHidden(doc, hidden), cueTypeVisibility: mode };
}

/** Per track only: every track hides what `trackId` hides. */
export function copyTypeVisibility(doc: ProjectDocument, trackId: string): ProjectDocument {
  const from = doc.tracks.find((track) => track.id === trackId);
  if (doc.cueTypeVisibility !== "perTrack" || !from) return doc;
  return mapTracks(doc, (track) => withHidden(doc, track, from.hiddenCueTypes));
}

/** Hides the types with no cue: on each track per track, on every track project wide. */
export function resetToUsedTypes(doc: ProjectDocument): ProjectDocument {
  const unused = (cues: ProjectDocument["cues"]) => {
    const used = new Set(cues.map((cue) => cue.typeId));
    return doc.cueTypes.filter((type) => !used.has(type.id)).map((type) => type.id);
  };
  if (doc.cueTypeVisibility === "project") return withTypesHidden(doc, new Set(unused(doc.cues)));
  return mapTracks(doc, (track) =>
    withHidden(doc, track, unused(doc.cues.filter((cue) => cue.trackId === track.id))),
  );
}
