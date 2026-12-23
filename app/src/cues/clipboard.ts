import type { Cue } from "../backend/port";
import { type ClipCue, type CueClip, editableCueIds } from "../document/cues";
import { MAX_FADE_SECONDS, parseCueNumber } from "../document/cueText";
import { MAX_TRIGGER_DELAY_SECONDS } from "../document/followers";
import { useDocument } from "../document/store";
import { cueRow } from "../exchange/exportCues";
import { fitsCell } from "../osc/syntax";
import { useSession } from "../project/session";
import type { Services } from "../services";
import { takesText } from "../shortcuts/keymap";
import { FRAME_RATES } from "../timecode/timecode";
import { playheadFrame, selectedTrackBounds } from "./bounds";
import { shownCues, useCueSession } from "./session";

export const CUE_MIME = "application/x-cuebo-cues+json";

// A day at the fastest rate a clip can carry, and as many cues as an imported table.
const MAX_OFFSET_FRAMES = 24 * 3600 * 60;
const MAX_CLIP_CUES = 50_000;

// Some systems keep only plain text on the clipboard; the last copy is kept here to match it.
let last: { clip: CueClip; text: string } | null = null;

// The same limits the project file is checked against on save, so a paste cannot break saving.
const isFade = (value: unknown) =>
  value === null ||
  (typeof value === "number" && Number.isFinite(value) && value >= 0 && value <= MAX_FADE_SECONDS);
const isNumber = (value: unknown) =>
  value === null || (typeof value === "string" && parseCueNumber(value).ok);
// A clip copied before cues had OSC messages has none; what is there must be a text that fits.
const isCellText = (value: unknown) =>
  value === undefined || (typeof value === "string" && fitsCell(value));
// A clip copied before cues had triggers has none.
const isTrigger = (value: unknown) => {
  if (value === undefined || value === null) return true;
  if (typeof value !== "object") return false;
  const { kind, delaySeconds } = value as Record<string, unknown>;
  return (
    (kind === "withPrevious" || kind === "afterPrevious") &&
    typeof delaySeconds === "number" &&
    Number.isFinite(delaySeconds) &&
    delaySeconds >= 0 &&
    delaySeconds <= MAX_TRIGGER_DELAY_SECONDS
  );
};

function isClipCue(value: unknown): value is ClipCue {
  if (typeof value !== "object" || value === null) return false;
  const cue = value as Record<string, unknown>;
  const type = cue.type as Record<string, unknown> | null;
  return (
    typeof type === "object" &&
    type !== null &&
    typeof type.name === "string" &&
    typeof type.color === "string" &&
    /^#[0-9a-fA-F]{6}$/.test(type.color) &&
    Number.isSafeInteger(cue.offsetFrames) &&
    (cue.offsetFrames as number) >= 0 &&
    (cue.offsetFrames as number) <= MAX_OFFSET_FRAMES &&
    typeof cue.label === "string" &&
    isNumber(cue.number) &&
    isFade(cue.fadeUp) &&
    isFade(cue.fadeDown) &&
    typeof cue.fadeToNext === "boolean" &&
    typeof cue.note === "string" &&
    isTrigger(cue.trigger) &&
    isCellText(cue.osc) &&
    isCellText(cue.command)
  );
}

// The clipboard may hold anything another program put there.
export function readClip(json: string): CueClip | null {
  try {
    const value: unknown = JSON.parse(json);
    if (typeof value !== "object" || value === null) return null;
    const { rate, cues } = value as Record<string, unknown>;
    if (!FRAME_RATES.includes(rate as CueClip["rate"]) || !Array.isArray(cues)) return null;
    if (cues.length === 0 || cues.length > MAX_CLIP_CUES || !cues.every(isClipCue)) return null;
    const whole = cues.map((cue: ClipCue) => ({
      ...cue,
      trigger: cue.trigger ?? null,
      osc: cue.osc ?? "",
      command: cue.command ?? "",
    }));
    return { rate: rate as CueClip["rate"], cues: whole };
  } catch {
    return null;
  }
}

function plainText(cues: readonly Cue[]): string {
  const { document } = useDocument.getState();
  return cues
    .map((cue) =>
      cueRow(document, cue)
        .map((cell) => cell.replace(/[\t\r\n]+/g, " "))
        .join("\t"),
    )
    .join("\n");
}

// A dialog, a text field or the start screen keeps copy and paste for itself.
function ours(): boolean {
  if (useSession.getState().screen !== "project") return false;
  if (document.querySelector('[aria-modal="true"]')) return false;
  return !takesText(document.activeElement);
}

function copy(event: ClipboardEvent, cut: boolean): void {
  if (!ours() || !event.clipboardData) return;
  const store = useDocument.getState();
  // A cut takes only what it removes, so pasting it back never doubles a locked cue.
  const ids = cut ? editableCueIds(store.document, store.selectedCueIds) : store.selectedCueIds;
  const clip = store.copyClip(ids);
  if (!clip) return;
  const chosen = new Set(ids);
  const text = plainText(
    store.document.cues.filter((cue) => chosen.has(cue.id)).sort((a, b) => a.frame - b.frame),
  );
  event.preventDefault();
  event.clipboardData.setData(CUE_MIME, JSON.stringify(clip));
  event.clipboardData.setData("text/plain", text);
  last = { clip, text };
  if (cut) store.removeCues(ids);
}

export function tellSkipped(count: number): void {
  if (count === 0) return;
  useSession.setState({ notice: { kind: "info", key: "cues.pasteSkipped", values: { count } } });
}

function paste(event: ClipboardEvent, reach: Pick<Services, "transport">): void {
  if (!ours() || !event.clipboardData) return;
  const data = event.clipboardData.getData(CUE_MIME);
  const text = event.clipboardData.getData("text/plain");
  const clip = data ? readClip(data) : last && text === last.text ? last.clip : null;
  const bounds = selectedTrackBounds();
  if (!clip || !bounds) return;
  event.preventDefault();
  const store = useDocument.getState();
  const at = playheadFrame(reach.transport, bounds);
  const { solo } = useCueSession.getState();
  const { ids, skipped } = store.pasteClip(clip, bounds.track.id, at, bounds.maxFrame, solo);
  if (ids.length > 0) useDocument.getState().selectCues(ids, ids[0] ?? null);
  // Pasted cues the search hides would sit selected out of sight: the list shows all again.
  const shown = new Set(shownCues().map((cue) => cue.id));
  if (ids.some((id) => !shown.has(id))) useCueSession.setState({ search: null });
  tellSkipped(skipped);
}

// WebKit's Edit menu has Copy and Cut off with no text selected, and Paste off outside a field,
// unless the page prevents these: so on macOS the menu could never send cues their events.
function canHandle(kind: "copy" | "cut" | "paste"): boolean {
  if (!ours()) return false;
  // Selected text turns Copy on by itself; outside a field it cannot be cut or pasted over.
  if (kind === "copy" && window.getSelection()?.isCollapsed === false) return false;
  const store = useDocument.getState();
  if (kind === "paste") return selectedTrackBounds() !== null;
  const ids =
    kind === "cut" ? editableCueIds(store.document, store.selectedCueIds) : store.selectedCueIds;
  return ids.length > 0;
}

/** Cut, copy and paste of cues through the page's clipboard events, which the Edit menu sends too. */
export function installCueClipboard(
  reach: Pick<Services, "transport">,
  target: Document = document,
): () => void {
  const onCopy = (event: ClipboardEvent) => copy(event, false);
  const onCut = (event: ClipboardEvent) => copy(event, true);
  const onPaste = (event: ClipboardEvent) => paste(event, reach);
  const enable = (kind: "copy" | "cut" | "paste") => (event: Event) => {
    if (canHandle(kind)) event.preventDefault();
  };
  const beforeCopy = enable("copy");
  const beforeCut = enable("cut");
  const beforePaste = enable("paste");
  target.addEventListener("copy", onCopy);
  target.addEventListener("cut", onCut);
  target.addEventListener("paste", onPaste);
  target.addEventListener("beforecopy", beforeCopy);
  target.addEventListener("beforecut", beforeCut);
  target.addEventListener("beforepaste", beforePaste);
  return () => {
    target.removeEventListener("copy", onCopy);
    target.removeEventListener("cut", onCut);
    target.removeEventListener("paste", onPaste);
    target.removeEventListener("beforecopy", beforeCopy);
    target.removeEventListener("beforecut", beforeCut);
    target.removeEventListener("beforepaste", beforePaste);
  };
}
