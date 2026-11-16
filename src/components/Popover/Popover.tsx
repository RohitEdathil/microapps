import {
  useCallback,
  useEffect,
  useId,
  useRef,
  type ReactElement,
  type ReactNode,
} from "react";

import "./Popover.css";

export type PopoverRole = "menu" | "listbox" | "tree" | "grid" | "dialog";

export interface PopoverTriggerProps {
  ref: (element: HTMLElement | null) => void;
  "aria-haspopup": PopoverRole;
  "aria-expanded": boolean;
  "aria-controls": string | undefined;
  onClick: () => void;
}

export interface PopoverProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  trigger: (props: PopoverTriggerProps) => ReactElement;
  children: ReactNode;
  role?: PopoverRole;
  label?: string;
  align?: "start" | "end";
  className?: string;
}

const FOCUSABLE_SELECTOR = [
  "button:not([disabled])",
  "[href]",
  "input:not([disabled])",
  "select:not([disabled])",
  "textarea:not([disabled])",
  '[tabindex]:not([tabindex="-1"])',
].join(", ");

function Popover({
  open,
  onOpenChange,
  trigger,
  children,
  role = "menu",
  label,
  align = "start",
  className,
}: PopoverProps) {
  const containerRef = useRef<HTMLDivElement>(null);
  const panelRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLElement | null>(null);
  const onOpenChangeRef = useRef(onOpenChange);
  const panelId = useId();

  useEffect(() => {
    onOpenChangeRef.current = onOpenChange;
  }, [onOpenChange]);

  useEffect(() => {
    if (!open) {
      return;
    }

    function handlePointerDown(event: PointerEvent) {
      if (!containerRef.current?.contains(event.target as Node)) {
        onOpenChangeRef.current(false);
      }
    }

    function handleFocusIn(event: FocusEvent) {
      if (!containerRef.current?.contains(event.target as Node)) {
        onOpenChangeRef.current(false);
      }
    }

    function handleKeyDown(event: KeyboardEvent) {
      if (event.key !== "Escape") {
        return;
      }

      onOpenChangeRef.current(false);
      triggerRef.current?.focus();
    }

    document.addEventListener("pointerdown", handlePointerDown);
    document.addEventListener("focusin", handleFocusIn);
    document.addEventListener("keydown", handleKeyDown);

    panelRef.current?.querySelector<HTMLElement>(FOCUSABLE_SELECTOR)?.focus();

    return () => {
      document.removeEventListener("pointerdown", handlePointerDown);
      document.removeEventListener("focusin", handleFocusIn);
      document.removeEventListener("keydown", handleKeyDown);
    };
  }, [open]);

  const setTriggerRef = useCallback((element: HTMLElement | null) => {
    triggerRef.current = element;
  }, []);

  const panelClasses = ["popover-panel", `popover-panel-${align}`, className]
    .filter(Boolean)
    .join(" ");

  return (
    <div className="popover" ref={containerRef}>
      {trigger({
        ref: setTriggerRef,
        "aria-haspopup": role,
        "aria-expanded": open,
        "aria-controls": open ? panelId : undefined,
        onClick: () => onOpenChangeRef.current(!open),
      })}

      {open && (
        <div
          id={panelId}
          ref={panelRef}
          role={role}
          aria-label={label}
          className={panelClasses}
        >
          {children}
        </div>
      )}
    </div>
  );
}

export default Popover;
