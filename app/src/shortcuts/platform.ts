export const isMac = (): boolean => /Mac|iPhone|iPad/.test(navigator.platform);

/** Cmd on macOS, Ctrl elsewhere. */
export const modKey = (event: { metaKey: boolean; ctrlKey: boolean }): boolean =>
  isMac() ? event.metaKey : event.ctrlKey;
