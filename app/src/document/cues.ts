import { fitsCell } from "../osc/syntax";
import { hiddenTypeIds } from "./cueQueries";
import { numberSeries, parseCueNumber } from "./cueText";
import { checkCueTypeName, findCueTypeByName } from "./cueTypes";
import { followerGaps, MAX_TRIGGER_DELAY_SECONDS, resolveFollowers } from "./followers";
import type { Cue, CueType, FrameRate, ProjectDocument, Trigger, TriggerKind } from "./model";
import { frameAtRate } from "./tracks";

export interface NewCue {
  trackId: string;
  typeId: string;
  frame: number;
  label?: string;
  number?: string | null;
  fadeUp?: number | null;
  fadeDown?: number | null;
  fadeToNext?: boolean;
  note?: string;
  trigger?: Trigger | null;
  osc?: string;
  command?: string;
}

export type CuePatch = Partial<
  Pick<Cue, "label" | "number" | "note" | "fadeUp" | "fadeDown" | "fadeToNext">
>;

export interface ClipCue {
  type: { name: string; color: string };
  offsetFrames: number;
  label: string;
  number: string | null;
  fadeUp: number | null;
  fadeDown: number | null;
  fadeToNext: boolean;
  note: string;
  trigger: Trigger | null;
  osc: string;
  command: string;
}

export interface CueClip {
  rate: FrameRate;
  cues: ClipCue[];
}

function cueFrom(input: NewCue, id: string): Cue {
  return {
    id,
    trackId: input.trackId,
    frame: input.frame,
    typeId: input.typeId,
    label: input.label ?? "",
    number: input.number ?? null,
    fadeUp: input.fadeUp ?? null,
    fadeDown: input.fadeDown ?? null,
    fadeToNext: input.fadeToNext ?? false,
    note: input.note ?? "",
    trigger: input.trigger ?? null,
    osc: input.osc ?? "",
    command: input.command ?? "",
  };
}

export function addCues(
  doc: ProjectDocument,
  cues: readonly NewCue[],
  newId: () => string,
): { doc: ProjectDocument; ids: string[] } {
  const tracks = new Set(doc.tracks.map((track) => track.id));
  const types = new Set(doc.cueTypes.map((type) => type.id));
  const added = cues
    .filter(
      (cue) =>
        tracks.has(cue.trackId) &&
        types.has(cue.typeId) &&
        Number.isInteger(cue.frame) &&
        cue.frame >= 0,
    )
    .map((cue) => cueFrom(cue, newId()));
  if (added.length === 0) return { doc, ids: [] };
  return { doc: { ...doc, cues: [...doc.cues, ...added] }, ids: added.map((cue) => cue.id) };
}

export function findCueAt(
  doc: ProjectDocument,
  trackId: string,
  typeId: string,
  frame: number,
): Cue | undefined {
  return doc.cues.find(
    (cue) => cue.trackId === trackId && cue.typeId === typeId && cue.frame === frame,
  );
}

function lockedTypes(doc: ProjectDocument): Set<string> {
  return new Set(doc.cueTypes.filter((type) => type.locked).map((type) => type.id));
}

/** The ids that exist and whose type is not locked, once each, in the order given. */
export function editableCueIds(doc: ProjectDocument, ids: readonly string[]): string[] {
  const locked = lockedTypes(doc);
  const editable = new Set(doc.cues.filter((cue) => !locked.has(cue.typeId)).map((cue) => cue.id));
  return [...new Set(ids)].filter((id) => editable.has(id));
}

// The whole group moves by one delta, cut short where its first or last cue meets an end.
export function groupDelta(cues: readonly Cue[], delta: number, maxFrame: number | null): number {
  if (cues.length === 0) return 0;
  // A loop, not a spread: a selection of a few hundred thousand cues would overflow the stack.
  let first = Number.POSITIVE_INFINITY;
  let last = Number.NEGATIVE_INFINITY;
  for (const cue of cues) {
    if (cue.frame < first) first = cue.frame;
    if (cue.frame > last) last = cue.frame;
  }
  const forward = maxFrame === null ? Number.POSITIVE_INFINITY : Math.max(0, maxFrame - last);
  return Math.max(-first, Math.min(Math.trunc(delta), forward));
}

const shifted = (doc: ProjectDocument, moving: ReadonlySet<string>, delta: number) => ({
  ...doc,
  cues: doc.cues.map((cue) => (moving.has(cue.id) ? { ...cue, frame: cue.frame + delta } : cue)),
});

/**
 * The delta `moveCues` takes: the group's, cut short too where a follow-on cue it pushes later
 * would land past `maxFrame`.
 */
export function moveDelta(
  doc: ProjectDocument,
  ids: readonly string[],
  deltaFrames: number,
  maxFrame: number | null,
): number {
  const moving = new Set(editableCueIds(doc, ids));
  let delta = groupDelta(
    doc.cues.filter((cue) => moving.has(cue.id)),
    deltaFrames,
    maxFrame,
  );
  if (maxFrame === null || delta <= 0 || !doc.cues.some((cue) => cue.trigger !== null)) {
    return delta;
  }
  const before = new Map(doc.cues.map((cue) => [cue.id, cue.frame]));
  // A follower moves with its anchor, so one cut is enough; a few more cover a changed order.
  for (let round = 0; round < 4 && delta > 0; round += 1) {
    const placed = resolveFollowers(doc, shifted(doc, moving, delta));
    let over = 0;
    for (const cue of placed.cues) {
      const old = before.get(cue.id) ?? cue.frame;
      if (moving.has(cue.id) || cue.frame <= maxFrame || cue.frame <= old) continue;
      over = Math.max(over, Math.min(cue.frame - maxFrame, cue.frame - old));
    }
    if (over === 0) break;
    delta = Math.max(0, delta - over);
  }
  return delta;
}

export function moveCues(
  doc: ProjectDocument,
  ids: readonly string[],
  deltaFrames: number,
  maxFrame: number | null,
): ProjectDocument {
  const delta = moveDelta(doc, ids, deltaFrames, maxFrame);
  if (delta === 0) return doc;
  return shifted(doc, new Set(editableCueIds(doc, ids)), delta);
}

/** Where `copyCues` puts its copies: the delta it takes, and the cues whose copy lands. */
export function copyLanding(
  doc: ProjectDocument,
  ids: readonly string[],
  deltaFrames: number,
  maxFrame: number | null,
): { delta: number; landing: Cue[]; skipped: number } {
  const copying = new Set(editableCueIds(doc, ids));
  const originals = doc.cues.filter((cue) => copying.has(cue.id));
  const delta = groupDelta(originals, deltaFrames, maxFrame);
  if (delta === 0) return { delta, landing: [], skipped: 0 };
  const taken = new Set(doc.cues.map((cue) => `${cue.trackId}@${cue.typeId}@${cue.frame}`));
  const landing = originals.filter(
    (cue) => !taken.has(`${cue.trackId}@${cue.typeId}@${cue.frame + delta}`),
  );
  return { delta, landing, skipped: ids.length - landing.length };
}

export function copyCues(
  doc: ProjectDocument,
  ids: readonly string[],
  deltaFrames: number,
  maxFrame: number | null,
  newId: () => string,
): { doc: ProjectDocument; ids: string[]; skipped: number } {
  const { delta, landing, skipped } = copyLanding(doc, ids, deltaFrames, maxFrame);
  if (landing.length === 0) return { doc, ids: [], skipped };
  const copies = landing.map((cue) => ({ ...cue, id: newId(), frame: cue.frame + delta }));
  return {
    doc: { ...doc, cues: [...doc.cues, ...copies] },
    ids: copies.map((cue) => cue.id),
    skipped,
  };
}

export function removeCues(doc: ProjectDocument, ids: readonly string[]): ProjectDocument {
  const removing = new Set(editableCueIds(doc, ids));
  if (removing.size === 0) return doc;
  return { ...doc, cues: doc.cues.filter((cue) => !removing.has(cue.id)) };
}

export function updateCue(doc: ProjectDocument, id: string, patch: CuePatch): ProjectDocument {
  if (editableCueIds(doc, [id]).length === 0) return doc;
  const current = doc.cues.find((cue) => cue.id === id);
  const keys = Object.keys(patch) as (keyof CuePatch)[];
  const same = keys.every((key) => patch[key] === undefined || patch[key] === current?.[key]);
  if (!current || same) return doc;
  return { ...doc, cues: doc.cues.map((cue) => (cue.id === id ? { ...cue, ...patch } : cue)) };
}

function setCueText(
  doc: ProjectDocument,
  id: string,
  field: "osc" | "command",
  text: string,
): ProjectDocument {
  // Refused, not cut: half a message is not what the person wrote.
  if (!fitsCell(text) || editableCueIds(doc, [id]).length === 0) return doc;
  const current = doc.cues.find((cue) => cue.id === id);
  if (!current || current[field] === text) return doc;
  return { ...doc, cues: doc.cues.map((cue) => (cue.id === id ? { ...cue, [field]: text } : cue)) };
}

/** The OSC message of a cue; "" leaves the message of its type to be sent. */
export function setCueOsc(doc: ProjectDocument, id: string, text: string): ProjectDocument {
  return setCueText(doc, id, "osc", text);
}

export function setCueCommand(doc: ProjectDocument, id: string, text: string): ProjectDocument {
  return setCueText(doc, id, "command", text);
}

/** Makes the cues followers of `kind`, kept where they are, or TC cues with `null`. */
export function setCueTrigger(
  doc: ProjectDocument,
  ids: readonly string[],
  kind: TriggerKind | null,
): ProjectDocument {
  const editable = editableCueIds(doc, ids);
  const wanted = new Set(editable);
  const gaps = kind === null ? new Map<string, number>() : followerGaps(doc, editable, kind);
  const changed = new Map<string, Cue>();
  for (const cue of doc.cues) {
    if (!wanted.has(cue.id)) continue;
    if (kind === null) {
      if (cue.trigger !== null) changed.set(cue.id, { ...cue, trigger: null });
      continue;
    }
    const delaySeconds = gaps.get(cue.id);
    if (cue.trigger?.kind !== kind && delaySeconds !== undefined) {
      changed.set(cue.id, { ...cue, trigger: { kind, delaySeconds } });
    }
  }
  if (changed.size === 0) return doc;
  return { ...doc, cues: doc.cues.map((cue) => changed.get(cue.id) ?? cue) };
}

/**
 * Gives the cues type `typeId`; locked cues, a locked type and a frame where that type already
 * has a cue are left alone. A follow-on cue keeps its time, following the cue before it in its
 * new type, or becomes a TC cue when there is none.
 */
export function setCueType(
  doc: ProjectDocument,
  ids: readonly string[],
  typeId: string,
): ProjectDocument {
  if (!doc.cueTypes.some((type) => type.id === typeId && !type.locked)) return doc;
  const wanted = new Set(editableCueIds(doc, ids));
  const slot = (cue: Cue) => `${cue.trackId}@${cue.frame}`;
  const taken = new Set(doc.cues.filter((cue) => cue.typeId === typeId).map(slot));
  const moving = new Set<string>();
  for (const cue of doc.cues) {
    if (!wanted.has(cue.id) || cue.typeId === typeId || taken.has(slot(cue))) continue;
    taken.add(slot(cue));
    moving.add(cue.id);
  }
  if (moving.size === 0) return doc;
  const retyped = {
    ...doc,
    cues: doc.cues.map((cue) => (moving.has(cue.id) ? { ...cue, typeId } : cue)),
  };
  const followers = retyped.cues.filter((cue) => moving.has(cue.id) && cue.trigger !== null);
  if (followers.length === 0) return retyped;
  const gaps = new Map<string, number>();
  for (const kind of ["withPrevious", "afterPrevious"] as const) {
    const of = followers.filter((cue) => cue.trigger?.kind === kind).map((cue) => cue.id);
    for (const [id, gap] of followerGaps(retyped, of, kind)) gaps.set(id, gap);
  }
  const anchored = {
    ...retyped,
    cues: retyped.cues.map((cue) => {
      if (!moving.has(cue.id) || !cue.trigger) return cue;
      const delaySeconds = gaps.get(cue.id);
      return {
        ...cue,
        trigger: delaySeconds === undefined ? null : { ...cue.trigger, delaySeconds },
      };
    }),
  };
  // A delay cut to fit (0 at least, 3600 at most) would move the cue: it stays put, as a TC
  // cue. One at a time, earliest first: a follower of a moved one moves too, yet may fit alone.
  const byFrame = [...followers].sort((a, b) => a.frame - b.frame);
  let result = anchored;
  for (;;) {
    const placed = new Map(resolveFollowers(doc, result).cues.map((cue) => [cue.id, cue.frame]));
    const drifted = byFrame.find((cue) => placed.get(cue.id) !== cue.frame);
    if (!drifted) return result;
    result = {
      ...result,
      cues: result.cues.map((cue) => (cue.id === drifted.id ? { ...cue, trigger: null } : cue)),
    };
  }
}

export function setCueTriggerDelay(
  doc: ProjectDocument,
  ids: readonly string[],
  seconds: number,
): ProjectDocument {
  if (!Number.isFinite(seconds) || seconds < 0 || seconds > MAX_TRIGGER_DELAY_SECONDS) return doc;
  const editable = new Set(editableCueIds(doc, ids));
  const changes = (cue: Cue) =>
    editable.has(cue.id) && cue.trigger !== null && cue.trigger.delaySeconds !== seconds;
  if (!doc.cues.some(changes)) return doc;
  return {
    ...doc,
    cues: doc.cues.map((cue) =>
      changes(cue) && cue.trigger
        ? { ...cue, trigger: { ...cue.trigger, delaySeconds: seconds } }
        : cue,
    ),
  };
}

/**
 * Writes start, start + step, … onto the cues in the order given; locked cues take no number.
 * A series that runs past the largest cue number is not written, and `fits` is false.
 */
export function renumberCues(
  doc: ProjectDocument,
  idsInOrder: readonly string[],
  start: string,
  step: string,
): { doc: ProjectDocument; fits: boolean } {
  const order = editableCueIds(doc, idsInOrder);
  if (order.length === 0) return { doc, fits: true };
  const numbers = numberSeries(start, step, order.length);
  if (!parseCueNumber(numbers.at(-1) ?? start).ok) return { doc, fits: false };
  const numberOf = new Map(order.map((id, index) => [id, numbers[index] ?? null]));
  const cues = doc.cues.map((cue) =>
    numberOf.has(cue.id) ? { ...cue, number: numberOf.get(cue.id) ?? null } : cue,
  );
  return { doc: { ...doc, cues }, fits: true };
}

export function clipFromCues(doc: ProjectDocument, ids: readonly string[]): CueClip | null {
  const wanted = new Set(ids);
  const picked = doc.cues.filter((cue) => wanted.has(cue.id));
  const track = doc.tracks.find((candidate) => candidate.id === picked[0]?.trackId);
  if (!track) return null;
  const types = new Map(doc.cueTypes.map((type) => [type.id, type]));
  const cues = picked
    .filter((cue) => cue.trackId === track.id && types.has(cue.typeId))
    .sort((a, b) => a.frame - b.frame);
  const first = cues[0];
  if (!first) return null;
  return {
    rate: track.frameRate,
    cues: cues.map((cue) => {
      const type = types.get(cue.typeId) as CueType;
      return {
        type: { name: type.name, color: type.color },
        offsetFrames: cue.frame - first.frame,
        label: cue.label,
        number: cue.number,
        fadeUp: cue.fadeUp,
        fadeDown: cue.fadeDown,
        fadeToNext: cue.fadeToNext,
        note: cue.note,
        trigger: cue.trigger,
        osc: cue.osc,
        command: cue.command,
      };
    }),
  };
}

export function pasteClip(
  doc: ProjectDocument,
  clip: CueClip,
  trackId: string,
  atFrame: number,
  maxFrame: number | null,
  newId: () => string,
  solo: readonly string[] | null = null,
): { doc: ProjectDocument; ids: string[]; skipped: number } {
  const track = doc.tracks.find((candidate) => candidate.id === trackId);
  if (!track) return { doc, ids: [], skipped: clip.cues.length };
  let cueTypes = doc.cueTypes;
  const pasted: Cue[] = [];
  let skipped = 0;
  // A cue only lands where the list would show it, and never on one of its type.
  const taken = new Set(
    doc.cues.filter((cue) => cue.trackId === trackId).map((cue) => `${cue.typeId}@${cue.frame}`),
  );
  const hidden = new Set(hiddenTypeIds(doc, trackId));
  const listed = (type: CueType) =>
    !type.locked && !hidden.has(type.id) && (solo === null || solo.includes(type.id));
  for (const item of clip.cues) {
    const frame = atFrame + frameAtRate(item.offsetFrames, clip.rate, track.frameRate);
    const current = { ...doc, cueTypes };
    let type = findCueTypeByName(current, item.type.name);
    const fits = frame >= 0 && (maxFrame === null || frame <= maxFrame);
    const usable = type
      ? listed(type) && !taken.has(`${type.id}@${frame}`)
      : solo === null && checkCueTypeName(current, item.type.name) === null;
    if (!fits || !usable) {
      skipped += 1;
      continue;
    }
    if (!type) {
      type = {
        id: newId(),
        name: item.type.name.trim(),
        color: item.type.color,
        hidden: false,
        locked: false,
        osc: "",
      };
      cueTypes = [...cueTypes, type];
    }
    taken.add(`${type.id}@${frame}`);
    pasted.push(
      cueFrom(
        {
          trackId,
          typeId: type.id,
          frame,
          label: item.label,
          number: item.number,
          fadeUp: item.fadeUp,
          fadeDown: item.fadeDown,
          fadeToNext: item.fadeToNext,
          note: item.note,
          trigger: item.trigger,
          osc: item.osc,
          command: item.command,
        },
        newId(),
      ),
    );
  }
  if (pasted.length === 0) return { doc, ids: [], skipped };
  return {
    doc: { ...doc, cueTypes, cues: [...doc.cues, ...pasted] },
    ids: pasted.map((cue) => cue.id),
    skipped,
  };
}
