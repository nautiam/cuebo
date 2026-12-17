import { Check, Ellipsis, type LucideIcon } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import "./ui.css";

/** `checked` makes the item a switch that shows whether it is on. */
export type MenuItem = [label: string, run: () => unknown, disabled?: boolean, checked?: boolean];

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
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const onPointer = (event: PointerEvent) => {
      if (!root.current?.contains(event.target as Node)) setOpen(false);
    };
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") setOpen(false);
    };
    document.addEventListener("pointerdown", onPointer);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("pointerdown", onPointer);
      document.removeEventListener("keydown", onKey);
    };
  }, [open]);

  return (
    <div ref={root} className="menu-anchor">
      <button
        type="button"
        className="icon-button"
        aria-label={label}
        title={Icon === Ellipsis ? undefined : label}
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
      >
        <Icon size={16} aria-hidden />
      </button>
      {open ? (
        <div className="menu" role="menu">
          {items.map(([itemLabel, run, disabled, checked]) => {
            const choose = () => {
              setOpen(false);
              void run();
            };
            return checked === undefined ? (
              <button
                key={itemLabel}
                type="button"
                role="menuitem"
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
