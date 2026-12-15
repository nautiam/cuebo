const TEXT_INPUT_TYPES = new Set([
  "",
  "text",
  "search",
  "number",
  "url",
  "email",
  "tel",
  "password",
]);

function isReloadKey(event: KeyboardEvent): boolean {
  if (event.altKey) return false;
  if (event.key === "F5") return !event.metaKey;
  if (event.key.toLowerCase() !== "r") return false;
  // Ctrl+R on Windows and Linux, Cmd+R on macOS, each with or without Shift.
  return event.ctrlKey !== event.metaKey;
}

function takesText(target: EventTarget | null): boolean {
  if (!(target instanceof Element)) return false;
  if (target.closest("textarea, [contenteditable]:not([contenteditable='false'])")) return true;
  const input = target.closest("input");
  return input !== null && TEXT_INPUT_TYPES.has((input.getAttribute("type") ?? "").toLowerCase());
}

/**
 * A reload sends the webview back to the start screen and drops an unsaved project, and the
 * default page menu offers one. Keys are only cancelled, never stopped, so shortcuts still see them.
 */
export function installPageGuards(target: Window = window): () => void {
  const onKeyDown = (event: KeyboardEvent) => {
    if (isReloadKey(event)) event.preventDefault();
  };
  const onContextMenu = (event: MouseEvent) => {
    if (!takesText(event.target)) event.preventDefault();
  };
  target.addEventListener("keydown", onKeyDown, true);
  target.addEventListener("contextmenu", onContextMenu, true);
  return () => {
    target.removeEventListener("keydown", onKeyDown, true);
    target.removeEventListener("contextmenu", onContextMenu, true);
  };
}
