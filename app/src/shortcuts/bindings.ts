import { type Action, comboOf, DEFAULT_KEYMAP } from "./keymap";

export type DropSlot =
  | "dropCue1"
  | "dropCue2"
  | "dropCue3"
  | "dropCue4"
  | "dropCue5"
  | "dropCue6"
  | "dropCue7"
  | "dropCue8"
  | "dropCue9"
  | "dropCue10";

export type Slot =
  | "playPause"
  | "skipBack"
  | "skipForward"
  | "previousCue"
  | "nextCue"
  | "toTrackStart"
  | "previousTrack"
  | "nextTrack"
  | "toggleReturnToStart"
  | "snapCuesToPlayhead"
  | "labelCue"
  | "fadeCue"
  | DropSlot;

/** In this order, which is also the order in which the settings file's keys win a clash. */
export const SLOTS: readonly Slot[] = [
  "playPause",
  "skipBack",
  "skipForward",
  "previousCue",
  "nextCue",
  "toTrackStart",
  "previousTrack",
  "nextTrack",
  "toggleReturnToStart",
  "snapCuesToPlayhead",
  "labelCue",
  "fadeCue",
  "dropCue1",
  "dropCue2",
  "dropCue3",
  "dropCue4",
  "dropCue5",
  "dropCue6",
  "dropCue7",
  "dropCue8",
  "dropCue9",
  "dropCue10",
];

export const DEFAULT_SLOT_KEYS: Record<Slot, string> = {
  playPause: "Space",
  skipBack: "ArrowLeft",
  skipForward: "ArrowRight",
  previousCue: "ArrowUp",
  nextCue: "ArrowDown",
  toTrackStart: ",",
  previousTrack: "<",
  nextTrack: ">",
  toggleReturnToStart: "R",
  snapCuesToPlayhead: "S",
  labelCue: "L",
  fadeCue: "F",
  dropCue1: "1",
  dropCue2: "2",
  dropCue3: "3",
  dropCue4: "4",
  dropCue5: "5",
  dropCue6: "6",
  dropCue7: "7",
  dropCue8: "8",
  dropCue9: "9",
  dropCue10: "0",
};

type Bindings = Record<string, string | null>;
type SkipSlot = "skipBack" | "skipForward";

// Small, medium and large step, then the same three that move the selected cues too.
const SKIP_ACTIONS: Record<SkipSlot, readonly Action[]> = {
  skipBack: [
    "nudgeBackSmall",
    "nudgeBackMedium",
    "nudgeBackLarge",
    "nudgeCuesBackSmall",
    "nudgeCuesBackMedium",
    "nudgeCuesBackLarge",
  ],
  skipForward: [
    "nudgeForwardSmall",
    "nudgeForwardMedium",
    "nudgeForwardLarge",
    "nudgeCuesForwardSmall",
    "nudgeCuesForwardMedium",
    "nudgeCuesForwardLarge",
  ],
};
const SKIP_PREFIXES = ["", "Shift+", "Mod+", "Alt+", "Alt+Shift+", "Mod+Alt+"] as const;

const isSkip = (slot: Slot): slot is SkipSlot => slot === "skipBack" || slot === "skipForward";

/** The actions a slot's key runs, in the order of `claims`. */
function actionsOf(slot: Slot): readonly Action[] {
  return isSkip(slot) ? SKIP_ACTIONS[slot] : [slot as Action];
}

/** Every combination a key on this slot makes. */
function claims(slot: Slot, key: string): string[] {
  return isSkip(slot) ? SKIP_PREFIXES.map((prefix) => `${prefix}${key}`) : [key];
}

const normal = (combo: string) => (combo.startsWith("Ctrl+") ? `Mod+${combo.slice(5)}` : combo);

/** What a combination no slot can take does: an action, or one of the page's own clipboard keys. */
export type FixedName = Action | "copy" | "cut" | "paste";

// What no slot can take: the combinations of the actions that are not slots, and the clipboard keys.
const slotActions = new Set<Action>(SLOTS.flatMap((slot) => actionsOf(slot)));
const FIXED = new Map<string, FixedName>([
  ["Mod+C", "copy"],
  ["Mod+X", "cut"],
  ["Mod+V", "paste"],
]);
for (const action of Object.keys(DEFAULT_KEYMAP) as Action[]) {
  if (slotActions.has(action)) continue;
  for (const combo of DEFAULT_KEYMAP[action]) FIXED.set(normal(combo), action);
}

const NOT_KEYS = new Set([
  "",
  "Escape",
  "Enter",
  "Tab",
  "Delete",
  "Backspace",
  "Shift",
  "Control",
  "Alt",
  "AltGraph",
  "Meta",
  "OS",
  "CapsLock",
  "NumLock",
  "ScrollLock",
  "Fn",
  "FnLock",
  "Hyper",
  "Super",
  "Dead",
  "Compose",
  "Process",
  "Unidentified",
]);
const MAX_KEY_CHARS = 20;

// The same test the keymap makes of a pressed key: one character that has no upper or lower case.
const isLetterOrDigit = (name: string) => /^[\p{L}\p{N}]$/u.test(name);
const isPunctuation = (name: string) =>
  name.length === 1 && name.toUpperCase() === name.toLowerCase();

// The key as the keymap writes it: a lone character in capitals, `Shift+` first. Null if it is no key.
function canonical(raw: unknown): { shift: boolean; name: string; key: string } | null {
  if (typeof raw !== "string") return null;
  const shift = raw.startsWith("Shift+") && raw.length > "Shift+".length;
  const body = shift ? raw.slice("Shift+".length) : raw;
  if (NOT_KEYS.has(body) || body.length > MAX_KEY_CHARS) return null;
  if (body.includes("+") && body !== "+") return null;
  const name = body.length === 1 ? body.toUpperCase() : body;
  // Shift turns punctuation into another character, so a key with it is never punctuation.
  if (shift && isPunctuation(name)) return null;
  return { shift, name, key: shift ? `Shift+${name}` : name };
}

/** Whether `key` can be on `slot`; for a move slot, no punctuation and no Shift. */
function usable(slot: Slot, raw: unknown): string | null {
  const parsed = canonical(raw);
  if (!parsed) return null;
  // Letters, digits and named keys only: Shift would turn a punctuation key into another character.
  const single = parsed.name.length === 1;
  if (isSkip(slot) && (parsed.shift || (single && !isLetterOrDigit(parsed.name)))) return null;
  return parsed.key;
}

type Resolved = Record<Slot, string | null>;

function resolve(bindings: Bindings): Resolved {
  const out = {} as Resolved;
  const taken = new Set<string>();
  const explicit = new Map<Slot, string | null>();
  for (const slot of SLOTS) {
    if (!Object.hasOwn(bindings, slot)) continue;
    const raw = bindings[slot];
    if (raw === null) {
      explicit.set(slot, null);
      continue;
    }
    const key = usable(slot, raw);
    if (key !== null && !claims(slot, key).some((combo) => FIXED.has(combo))) {
      explicit.set(slot, key);
    }
  }
  // A key written in the file beats a stock key; among written keys, the earlier slot wins.
  for (const slot of SLOTS) {
    if (!explicit.has(slot)) continue;
    const key = explicit.get(slot) ?? null;
    const mine = key === null ? [] : claims(slot, key);
    if (key === null || mine.some((combo) => taken.has(combo))) {
      out[slot] = null;
      continue;
    }
    for (const combo of mine) taken.add(combo);
    out[slot] = key;
  }
  for (const slot of SLOTS) {
    if (explicit.has(slot)) continue;
    const key = DEFAULT_SLOT_KEYS[slot];
    const mine = claims(slot, key);
    if (mine.some((combo) => taken.has(combo))) {
      out[slot] = null;
      continue;
    }
    for (const combo of mine) taken.add(combo);
    out[slot] = key;
  }
  return out;
}

/** The key a slot has: its own, its stock key when the file says nothing, or null when none. */
export function slotKey(bindings: Bindings, slot: Slot): string | null {
  return resolve(bindings)[slot];
}

/** The keymap with the slots' keys put in; with no bindings it is the default keymap. */
export function effectiveKeymap(bindings: Bindings): Record<Action, string[]> {
  const map = Object.fromEntries(
    (Object.keys(DEFAULT_KEYMAP) as Action[]).map((action) => [
      action,
      [...DEFAULT_KEYMAP[action]],
    ]),
  ) as Record<Action, string[]>;
  const keys = resolve(bindings);
  for (const slot of SLOTS) {
    const key = keys[slot];
    const mine = key === null ? [] : claims(slot, key);
    actionsOf(slot).forEach((action, index) => {
      const combo = mine[index];
      map[action] = combo === undefined ? [] : [combo];
    });
  }
  return map;
}

const IGNORED_KEYS = new Set(["Escape", "Enter", "Tab"]);

/** The key a person pressed to give a slot, "remove" for Delete or Backspace, or null if it is none. */
export function captureKey(event: KeyboardEvent): string | "remove" | null {
  if (event.ctrlKey || event.metaKey || event.altKey) return null;
  if (event.key === "Delete" || event.key === "Backspace") return "remove";
  if (IGNORED_KEYS.has(event.key) || NOT_KEYS.has(event.key)) return null;
  const combo = comboOf(event, false);
  return combo === null ? null : (canonical(combo)?.key ?? null);
}

export type AssignCheck =
  | { ok: true; takenFrom: Slot[] }
  | { ok: false; reason: "invalid" }
  | { ok: false; reason: "fixed"; combo: string; action: FixedName }
  | { ok: false; reason: "variant"; combo: string; other: Slot };

/**
 * What giving `key` to `slot` would do. A key another slot has as its own is taken from it; a key
 * that would be one of the other slot's Shift, Mod or Alt variants is refused, both ways round.
 */
export function checkAssign(bindings: Bindings, slot: Slot, key: string | null): AssignCheck {
  if (key === null) return { ok: true, takenFrom: [] };
  const clean = usable(slot, key);
  if (clean === null) return { ok: false, reason: "invalid" };
  const mine = claims(slot, clean);
  for (const combo of mine) {
    const action = FIXED.get(combo);
    if (action) return { ok: false, reason: "fixed", combo, action };
  }
  const current = resolve(bindings);
  const takenFrom: Slot[] = [];
  for (const other of SLOTS) {
    const theirs = current[other];
    if (other === slot || theirs === null) continue;
    if (theirs === clean) {
      takenFrom.push(other);
      continue;
    }
    const clash = claims(other, theirs).find((combo) => mine.includes(combo));
    if (clash) return { ok: false, reason: "variant", combo: clash, other };
  }
  return { ok: true, takenFrom };
}

/** The bindings with `key` on `slot` (null leaves it with no key); unchanged if it cannot be. */
export function assignKey(bindings: Bindings, slot: Slot, key: string | null): Bindings {
  if (key === null) return { ...bindings, [slot]: null };
  const check = checkAssign(bindings, slot, key);
  if (!check.ok) return bindings;
  const clean = usable(slot, key) as string;
  const next: Bindings = { ...bindings };
  for (const other of check.takenFrom) next[other] = null;
  if (clean === DEFAULT_SLOT_KEYS[slot]) delete next[slot];
  else next[slot] = clean;
  return next;
}

const ARROWS: Record<string, string> = {
  ArrowLeft: "←",
  ArrowRight: "→",
  ArrowUp: "↑",
  ArrowDown: "↓",
};

/** A key as it is shown to a person. */
export function keyLabel(key: string): string {
  return key
    .split("+")
    .map((part) => ARROWS[part] ?? part)
    .join("+");
}
