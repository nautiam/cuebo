import { useEffect } from "react";
import { useServices } from "../services";
import { runAction } from "./actions";
import { allowsRepeat, DEFAULT_KEYMAP, matchAction } from "./keymap";
import { isMac as onMac } from "./platform";

export function useShortcuts(): void {
  const { transport, lifecycle } = useServices();
  useEffect(() => {
    const isMac = onMac();
    let spaceTaken = false;
    const onKeyDown = (event: KeyboardEvent) => {
      const action = matchAction(event, DEFAULT_KEYMAP, isMac);
      // A dialog keeps the keyboard to itself.
      if (!action || document.querySelector('[aria-modal="true"]')) return;
      event.preventDefault();
      spaceTaken = event.key === " ";
      if (event.repeat && !allowsRepeat(action)) return;
      runAction(action, { transport, lifecycle });
    };
    // Some engines press a focused button on the release of Space, not on the press.
    const onKeyUp = (event: KeyboardEvent) => {
      if (event.key === " " && spaceTaken) event.preventDefault();
      spaceTaken = false;
    };
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("keyup", onKeyUp);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("keyup", onKeyUp);
    };
  }, [transport, lifecycle]);
}
