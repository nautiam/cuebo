import { exactFps } from "../timecode/timecode";
import type { Cue, FrameRate, ProjectDocument, Trigger, TriggerKind } from "./model";

export const MAX_TRIGGER_DELAY_SECONDS = 3600;

const groupKey = (cue: Cue) => `${cue.trackId}\u0000${cue.typeId}`;

function framesPerSecond(rate: FrameRate | undefined): number {
  const [frames, seconds] = exactFps(rate ?? "30");
  return frames / seconds;
}

/** How long the fade of `anchor` holds an "after previous" follower back, in seconds. */
export function fadeSeconds(anchor: Cue): number {
  if (anchor.fadeToNext) return 0;
  return Math.max(anchor.fadeUp ?? 0, anchor.fadeDown ?? 0);
}

/**
 * Indices of `count` cues in the order anchors are taken from: by frame, a follower before a TC
 * cue at the same frame. Packed followers pushed onto or past a TC cue stay before it.
 */
function orderOf(
  count: number,
  frameOf: (index: number) => number,
  follows: (index: number) => boolean,
): number[] {
  const sorted = Array.from({ length: count }, (_, index) => index);
  sorted.sort((a, b) => frameOf(a) - frameOf(b) || Number(follows(b)) - Number(follows(a)));
  const out: number[] = [];
  let lastFollower = Number.NEGATIVE_INFINITY;
  let i = 0;
  while (i < count) {
    const at = sorted[i] as number;
    i += 1;
    if (follows(at)) {
      out.push(at);
      lastFollower = Math.max(lastFollower, frameOf(at));
      continue;
    }
    if (lastFollower >= frameOf(at)) {
      // Only a packed chain reaches a TC cue's frame, so the run that goes on from it is that chain.
      let reached = lastFollower;
      while (i < count) {
        const next = sorted[i] as number;
        if (!follows(next) || frameOf(next) !== reached + 1) break;
        out.push(next);
        reached = frameOf(next);
        i += 1;
      }
      lastFollower = reached;
    }
    out.push(at);
  }
  return out;
}

/** The cues of one track and type in the order anchors are taken from. */
export function followerOrder(cues: readonly Cue[]): Cue[] {
  const order = orderOf(
    cues.length,
    (i) => (cues[i] as Cue).frame,
    (i) => (cues[i] as Cue).trigger !== null,
  );
  return order.map((i) => cues[i] as Cue);
}

function gapSeconds(cue: Cue, anchor: Cue, kind: TriggerKind, rate: number): number {
  const lead = kind === "afterPrevious" ? fadeSeconds(anchor) : 0;
  return (cue.frame - anchor.frame) / rate - lead;
}

/** The cue each of `ids` would follow, from the order of its track and type. */
export function anchorsOf(doc: ProjectDocument, ids: readonly string[]): Map<string, Cue> {
  const wanted = new Set(ids);
  const keys = new Set(doc.cues.filter((cue) => wanted.has(cue.id)).map(groupKey));
  const groups = new Map<string, Cue[]>();
  for (const cue of doc.cues) {
    const key = groupKey(cue);
    if (!keys.has(key)) continue;
    const group = groups.get(key);
    if (group) group.push(cue);
    else groups.set(key, [cue]);
  }
  const anchors = new Map<string, Cue>();
  for (const group of groups.values()) {
    const ordered = followerOrder(group);
    for (let i = 1; i < ordered.length; i += 1) {
      const cue = ordered[i] as Cue;
      if (wanted.has(cue.id)) anchors.set(cue.id, ordered[i - 1] as Cue);
    }
  }
  return anchors;
}

/**
 * The delay that keeps each of `ids` where it is as a follower of `kind`, in seconds; 0 at least.
 * Cues with no anchor are left out.
 */
export function followerGaps(
  doc: ProjectDocument,
  ids: readonly string[],
  kind: TriggerKind,
): Map<string, number> {
  const anchors = anchorsOf(doc, ids);
  const rates = new Map(doc.tracks.map((track) => [track.id, framesPerSecond(track.frameRate)]));
  const gaps = new Map<string, number>();
  for (const cue of doc.cues) {
    const anchor = anchors.get(cue.id);
    if (!anchor) continue;
    const gap = gapSeconds(cue, anchor, kind, rates.get(cue.trackId) ?? framesPerSecond(undefined));
    gaps.set(cue.id, Math.min(MAX_TRIGGER_DELAY_SECONDS, Math.max(0, gap)));
  }
  return gaps;
}

export function followerGap(doc: ProjectDocument, cueId: string, kind: TriggerKind): number {
  return followerGaps(doc, [cueId], kind).get(cueId) ?? 0;
}

type Groups = Map<string, Map<string, Cue[]>>;

function addTo(groups: Groups, cue: Cue): void {
  let byType = groups.get(cue.trackId);
  if (!byType) {
    byType = new Map();
    groups.set(cue.trackId, byType);
  }
  if (!byType.has(cue.typeId)) byType.set(cue.typeId, []);
}

/** The cues of the groups already in `groups`, filled in document order. */
function fill(groups: Groups, cues: readonly Cue[]): void {
  for (const cue of cues) groups.get(cue.trackId)?.get(cue.typeId)?.push(cue);
}

const sameTrigger = (a: Trigger | null, b: Trigger | null) =>
  a === b || (a !== null && b !== null && a.kind === b.kind && a.delaySeconds === b.delaySeconds);

/**
 * Places every follower of `after` from its anchor; `before` is the document the change was made
 * to, which tells a moved follower from one whose anchor moved. Returns `after` itself when no
 * follower changes. `resolveFollowers(doc, doc)` places every follower of `doc`.
 */
export function resolveFollowers(before: ProjectDocument, after: ProjectDocument): ProjectDocument {
  const everything = before === after;
  if (!everything && before.cues === after.cues && sameRates(before, after)) return after;
  if (!after.cues.some((cue) => cue.trigger !== null)) return after;

  // Only the groups a change touched are placed again; the rest cannot have moved.
  const redo: Groups = new Map();
  if (everything) {
    for (const cue of after.cues) if (cue.trigger !== null) addTo(redo, cue);
  } else {
    markChanged(before, after, redo);
  }
  if (redo.size === 0) return after;
  const earlier: Groups = new Map(
    [...redo].map(([trackId, byType]) => [
      trackId,
      new Map([...byType.keys()].map((t) => [t, []])),
    ]),
  );
  fill(redo, after.cues);
  fill(earlier, before.cues);

  const rates = new Map(after.tracks.map((track) => [track.id, track.frameRate]));
  const updates = new Map<string, Cue>();
  for (const [trackId, byType] of redo) {
    const rate = framesPerSecond(rates.get(trackId));
    for (const [typeId, cues] of byType) {
      if (!cues.some((cue) => cue.trigger !== null)) continue;
      resolveGroup(cues, earlier.get(trackId)?.get(typeId) ?? [], rate, updates);
    }
  }
  if (updates.size === 0) return after;
  return { ...after, cues: after.cues.map((cue) => updates.get(cue.id) ?? cue) };
}

function sameRates(before: ProjectDocument, after: ProjectDocument): boolean {
  if (before.tracks === after.tracks) return true;
  const rates = new Map(before.tracks.map((track) => [track.id, track.frameRate]));
  return after.tracks.every((track) => rates.get(track.id) === track.frameRate);
}

function markChanged(before: ProjectDocument, after: ProjectDocument, redo: Groups): void {
  const a = after.cues;
  const b = before.cues;
  // Edits keep the list in place, so cues are first compared where they stand.
  let aligned = a.length === b.length;
  if (aligned) {
    for (let i = 0; i < a.length; i += 1) {
      const now = a[i] as Cue;
      const was = b[i] as Cue;
      if (now === was) continue;
      if (now.id !== was.id) {
        aligned = false;
        break;
      }
      addTo(redo, now);
      addTo(redo, was);
    }
  }
  if (!aligned) {
    const old = new Map(b.map((cue) => [cue.id, cue]));
    for (const cue of a) {
      const was = old.get(cue.id);
      old.delete(cue.id);
      if (was === cue) continue;
      addTo(redo, cue);
      if (was) addTo(redo, was);
    }
    for (const gone of old.values()) addTo(redo, gone);
  }
  if (!sameRates(before, after)) {
    const rates = new Map(before.tracks.map((track) => [track.id, track.frameRate]));
    const retimed = new Set(
      after.tracks.filter((track) => rates.get(track.id) !== track.frameRate).map((t) => t.id),
    );
    for (const cue of a) if (retimed.has(cue.trackId)) addTo(redo, cue);
  }
}

function resolveGroup(cues: Cue[], earlier: Cue[], rate: number, updates: Map<string, Cue>): void {
  const count = cues.length;
  // Where each cue stood before, by index into `earlier`, and the other way round; -1 for none.
  const was = new Int32Array(count).fill(-1);
  const nowOf = new Int32Array(earlier.length).fill(-1);
  let aligned = earlier.length === count;
  for (let i = 0; aligned && i < count; i += 1) {
    if ((earlier[i] as Cue).id !== (cues[i] as Cue).id) aligned = false;
  }
  if (aligned) {
    for (let i = 0; i < count; i += 1) {
      was[i] = i;
      nowOf[i] = i;
    }
  } else {
    const index = new Map(earlier.map((cue, i) => [cue.id, i]));
    for (let i = 0; i < count; i += 1) {
      const j = index.get((cues[i] as Cue).id);
      if (j === undefined) continue;
      was[i] = j;
      nowOf[j] = i;
    }
  }
  const moved = (i: number) =>
    (was[i] as number) >= 0 && (earlier[was[i] as number] as Cue).frame !== (cues[i] as Cue).frame;

  // Who followed whom before the change decides who goes along with a moved anchor.
  const glued = new Map<number, number>();
  const isGlued = new Uint8Array(count);
  const toTc = new Uint8Array(count);
  const selfMoved = new Uint8Array(count);
  let touched = !aligned;
  for (let i = 0; !touched && i < count; i += 1) touched = moved(i);
  if (touched) {
    const previous = orderOf(
      earlier.length,
      (j) => (earlier[j] as Cue).frame,
      (j) => (earlier[j] as Cue).trigger !== null,
    );
    const displaced = new Uint8Array(count);
    for (let k = 0; k < previous.length; k += 1) {
      const i = nowOf[previous[k] as number] as number;
      if (i < 0) continue;
      const cue = cues[i] as Cue;
      if (moved(i)) displaced[i] = 1;
      if (cue.trigger === null || k === 0) continue;
      const a = nowOf[previous[k - 1] as number] as number;
      if (a < 0) {
        toTc[i] = 1;
      } else if (displaced[a] && (!moved(i) || moved(a))) {
        glued.set(a, i);
        isGlued[i] = 1;
        displaced[i] = 1;
      } else if (moved(i)) {
        if (cue.frame <= (cues[a] as Cue).frame) toTc[i] = 1;
        else selfMoved[i] = 1;
      }
    }
  }

  const free: number[] = [];
  for (let i = 0; i < count; i += 1) if (!isGlued[i]) free.push(i);
  const follows = (i: number) => !toTc[i] && (cues[i] as Cue).trigger !== null;
  const ordered: number[] = [];
  const heads = orderOf(
    free.length,
    (k) => (cues[free[k] as number] as Cue).frame,
    (k) => follows(free[k] as number),
  );
  for (const k of heads) {
    let link: number | undefined = free[k] as number;
    while (link !== undefined) {
      ordered.push(link);
      link = glued.get(link);
    }
  }
  const first = ordered[0];
  if (first !== undefined) toTc[first] = 1;

  const nextTc = new Float64Array(ordered.length);
  let next = Number.POSITIVE_INFINITY;
  for (let k = ordered.length - 1; k >= 0; k -= 1) {
    nextTc[k] = next;
    const i = ordered[k] as number;
    if (!follows(i)) next = (cues[i] as Cue).frame;
  }

  let top = Number.NEGATIVE_INFINITY;
  let anchor: Cue | undefined;
  for (let k = 0; k < ordered.length; k += 1) {
    const current = cues[ordered[k] as number] as Cue;
    let cue = current;
    const i = ordered[k] as number;
    if (!follows(i)) {
      if (current.trigger !== null) cue = { ...current, trigger: null };
    } else if (anchor && current.trigger) {
      let trigger: Trigger = current.trigger;
      let keepAsTc = false;
      if (selfMoved[i]) {
        const seconds = gapSeconds(current, anchor, trigger.kind, rate);
        // Too far for a delay the file can hold: it stays where it was put, as a TC cue.
        if (seconds > MAX_TRIGGER_DELAY_SECONDS) keepAsTc = true;
        else trigger = { kind: trigger.kind, delaySeconds: Math.max(0, seconds) };
      }
      if (keepAsTc) {
        cue = { ...current, trigger: null };
      } else {
        const lead = trigger.kind === "afterPrevious" ? fadeSeconds(anchor) : 0;
        const wanted = anchor.frame + Math.round((lead + trigger.delaySeconds) * rate);
        const frame = Math.max(top + 1, Math.min(wanted, (nextTc[k] as number) - 1));
        const kept = sameTrigger(current.trigger, trigger) ? current.trigger : trigger;
        if (frame !== current.frame || kept !== current.trigger) {
          cue = { ...current, frame, trigger: kept };
        }
      }
    }
    top = Math.max(top, cue.frame);
    anchor = cue;
    if (cue !== current) updates.set(cue.id, cue);
  }
}
