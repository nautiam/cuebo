import { Check, Ellipsis, type LucideIcon } from "lucide-react";
import { type KeyboardEvent, useEffect, useRef, useState } from "react";
import "./ui.css";

/** `checked` makes the item a switch that shows whether it is on. */
export type MenuItem = [label: string, run: () => unknown, disabled?: boolean, checked?: boolean];

type Start = "first" | "last";

const enabled = (list: HTMLElement | null) => [
  ...(list?.querySelectorAll<HTMLButtonElement>("button:not(:disabled)") ?? []),
];

/** A "…" button, or `icon`, with a list of commands under it. */
export function Menu({
  label,
  items,
  icon: Icon = Ellipsis,
}: {
  label: string;
  items: MenuItem[];
  icon?: LucideIcon;
}) {
  const [open, setOpen] = useState<Start | null>(null);
  const root = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  const list = useRef<HTMLDivElement>(null);

  // Back to the button first, so a dialog the item opens returns the keyboard there.
  const close = () => {
    setOpen(null);
    button.current?.focus();
  };

  useEffect(() => {
    if (!open) return;
    const all = enabled(list.current);
    (open === "last" ? all.at(-1) : all[0])?.focus();
    const box = root.current;
    const onPointer = (event: PointerEvent) => {
      if (!box?.contains(event.target as Node)) setOpen(null);
    };
    const onLeave = (event: FocusEvent) => {
      if (!box?.contains(event.relatedTarget as Node | null)) setOpen(null);
    };
    document.addEventListener("pointerdown", onPointer);
    box?.addEventListener("focusout", onLeave);
    return () => {
      document.removeEventListener("pointerdown", onPointer);
      box?.removeEventListener("focusout", onLeave);
    };
  }, [open]);

  // Every key stops here, so the page's own keys (arrows, Space, Delete) wait while the menu is open.
  const onMenuKey = (event: KeyboardEvent) => {
    const all = enabled(list.current);
    const at = all.indexOf(document.activeElement as HTMLButtonElement);
    const to =
      event.key === "ArrowDown"
        ? all[(at + 1) % all.length]
        : event.key === "ArrowUp"
          ? all[(at - 1 + all.length) % all.length]
          : event.key === "Home"
            ? all[0]
            : event.key === "End"
              ? all.at(-1)
              : undefined;
    const press = event.key === " " || event.key === "Enter";
    if (to) to.focus();
    else if (event.key === "Escape") close();
    // Any other key stays here but keeps its default; a Ctrl, Cmd or Alt combo goes on to the page.
    else if (!press) {
      if (!event.ctrlKey && !event.metaKey && !event.altKey) event.stopPropagation();
      return;
    }
    if (!press) event.preventDefault();
    event.stopPropagation();
  };

  const onButtonKey = (event: KeyboardEvent) => {
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
    event.preventDefault();
    event.stopPropagation();
    setOpen(event.key === "ArrowUp" ? "last" : "first");
  };

  return (
    <div ref={root} className="menu-anchor">
      <button
        ref={button}
        type="button"
        className="icon-button"
        aria-label={label}
        title={Icon === Ellipsis ? undefined : label}
        aria-haspopup="menu"
        aria-expanded={open !== null}
        onClick={() => (open ? close() : setOpen("first"))}
        onKeyDown={onButtonKey}
      >
        <Icon size={16} aria-hidden />
      </button>
      {open ? (
        <div
          ref={list}
          className="menu"
          role="menu"
          aria-label={label}
          onKeyDown={onMenuKey}
          // A click keeps the keyboard where it is: WebKit does not focus a clicked button.
          onMouseDown={(event) => event.preventDefault()}
        >
          {items.map(([itemLabel, run, disabled, checked]) => {
            const choose = () => {
              close();
              void run();
            };
            return checked === undefined ? (
              <button
                key={itemLabel}
                type="button"
                role="menuitem"
                tabIndex={-1}
                disabled={disabled}
                onClick={choose}
              >
                {itemLabel}
              </button>
            ) : (
              <button
                key={itemLabel}
                type="button"
                role="menuitemcheckbox"
                tabIndex={-1}
                aria-checked={checked}
                disabled={disabled}
                onClick={choose}
              >
                <span className="menu-check" aria-hidden>
                  {checked ? <Check size={14} /> : null}
                </span>
                {itemLabel}
              </button>
            );
          })}
        </div>
      ) : null}
    </div>
  );
}
