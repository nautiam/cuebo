import {
  type KeyboardEvent as ReactKeyboardEvent,
  type ReactNode,
  useEffect,
  useId,
  useRef,
} from "react";
import "./ui.css";

interface ModalProps {
  title: string;
  onCancel: () => void;
  children?: ReactNode;
  actions: ReactNode;
  wide?: boolean;
}

const FOCUSABLE =
  'button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [href], [tabindex]:not([tabindex="-1"])';

// Dialogs open over one another; only the one opened last answers the keyboard.
const open: symbol[] = [];

function keepFocusInside(box: HTMLElement, event: KeyboardEvent) {
  const items = [...box.querySelectorAll<HTMLElement>(FOCUSABLE)];
  const first = items[0];
  const last = items.at(-1);
  const active = document.activeElement;
  if (!first || !last) {
    event.preventDefault();
    box.focus();
  } else if (event.shiftKey && (active === first || active === box || !box.contains(active))) {
    event.preventDefault();
    last.focus();
  } else if (!event.shiftKey && (active === last || active === box || !box.contains(active))) {
    event.preventDefault();
    first.focus();
  }
}

// Controls that use Enter for themselves; a form submits itself.
const OWN_ENTER = [
  "textarea",
  "select",
  "button",
  "a[href]",
  "[contenteditable]",
  "form",
  '[role="combobox"][aria-expanded="true"]',
  ...["listbox", "option", "grid", "gridcell", "tab", "menu", "menuitem", "tree", "treeitem"].map(
    (role) => `[role="${role}"]`,
  ),
].join(", ");

/** Enter presses the dialog's primary button; a danger button is never primary. */
function pressPrimary(box: HTMLElement, event: ReactKeyboardEvent) {
  if (event.key !== "Enter" || event.defaultPrevented || event.nativeEvent.isComposing) return;
  if (event.shiftKey || event.ctrlKey || event.altKey || event.metaKey) return;
  const target = event.target as Element;
  // A dialog opened inside this one answers for itself.
  if (target.closest('[role="dialog"]') !== box) return;
  if (target !== box && target.closest(OWN_ENTER)) return;
  const primary = box.querySelector<HTMLButtonElement>(".modal-actions .button-primary");
  if (!primary || primary.disabled) return;
  event.preventDefault();
  primary.click();
}

export function Modal({ title, onCancel, children, actions, wide }: ModalProps) {
  const titleId = useId();
  const box = useRef<HTMLDivElement>(null);
  const cancel = useRef(onCancel);
  cancel.current = onCancel;

  useEffect(() => {
    const me = Symbol();
    open.push(me);
    const previous = document.activeElement;
    const first = box.current?.querySelector<HTMLElement>("[data-autofocus]") ?? box.current;
    first?.focus();
    const onKey = (event: KeyboardEvent) => {
      if (open.at(-1) !== me) return;
      if (event.key === "Tab" && box.current) keepFocusInside(box.current, event);
      if (event.key !== "Escape") return;
      event.stopPropagation();
      cancel.current();
    };
    document.addEventListener("keydown", onKey, true);
    return () => {
      document.removeEventListener("keydown", onKey, true);
      open.splice(open.indexOf(me), 1);
      if (previous instanceof HTMLElement && previous.isConnected) previous.focus();
    };
  }, []);

  return (
    <div className="modal-backdrop">
      <div
        ref={box}
        className={wide ? "modal modal-wide" : "modal"}
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        tabIndex={-1}
        onKeyDown={(event) => {
          if (box.current) pressPrimary(box.current, event);
        }}
      >
        <h2 id={titleId} className="modal-title">
          {title}
        </h2>
        {children ? <div className="modal-body">{children}</div> : null}
        <div className="modal-actions">{actions}</div>
      </div>
    </div>
  );
}
