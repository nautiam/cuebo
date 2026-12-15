import { Ellipsis } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import "../components/ui.css";
import { useServices } from "../services";

export function ProjectMenu() {
  const { t } = useTranslation();
  const { lifecycle } = useServices();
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

  const items: [label: string, run: () => Promise<unknown>][] = [
    [t("project.new"), lifecycle.newProject],
    [t("project.open"), () => lifecycle.openProject()],
    [t("project.save"), lifecycle.save],
    [t("project.saveAs"), lifecycle.saveAs],
    [t("project.close"), lifecycle.closeToStart],
  ];

  return (
    <div ref={root} className="menu-anchor">
      <button
        type="button"
        className="icon-button"
        aria-label={t("project.menu")}
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
      >
        <Ellipsis size={16} aria-hidden />
      </button>
      {open ? (
        <div className="menu" role="menu">
          {items.map(([label, run]) => (
            <button
              key={label}
              type="button"
              role="menuitem"
              onClick={() => {
                setOpen(false);
                void run();
              }}
            >
              {label}
            </button>
          ))}
        </div>
      ) : null}
    </div>
  );
}
