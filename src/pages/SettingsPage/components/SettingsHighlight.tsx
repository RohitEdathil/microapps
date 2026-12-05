import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type HTMLAttributes,
  type ReactNode,
  type RefCallback,
} from "react";

const FOCUSABLE_SELECTOR =
  "input, textarea, select, button, a[href], [tabindex]:not([tabindex='-1'])";

interface SettingsHighlightContextValue {
  item: string | null;
  register: (id: string, node: HTMLElement) => () => void;
}

const SettingsHighlightContext =
  createContext<SettingsHighlightContextValue | null>(null);

/**
 * Owns the highlighted item for one settings section.
 *
 * Sections render their items with `SettingsItem`; the provider scrolls to and
 * focuses the matching one once it has mounted, including after async loads.
 */
export function SettingsHighlightProvider({
  item,
  children,
}: {
  item: string | null;
  children: ReactNode;
}) {
  const [nodes, setNodes] = useState<ReadonlyMap<string, HTMLElement>>(
    () => new Map(),
  );
  const highlighted = useRef<string | null>(null);

  const register = useCallback((id: string, node: HTMLElement) => {
    setNodes((current) => {
      if (current.get(id) === node) {
        return current;
      }

      return new Map(current).set(id, node);
    });

    return () => {
      setNodes((current) => {
        if (current.get(id) !== node) {
          return current;
        }

        const next = new Map(current);
        next.delete(id);
        return next;
      });
    };
  }, []);

  useEffect(() => {
    if (!item) {
      highlighted.current = null;
      return;
    }

    if (highlighted.current === item) {
      return;
    }

    const node = nodes.get(item);

    if (!node) {
      return;
    }

    highlighted.current = item;
    node.scrollIntoView({ block: "center", behavior: "smooth" });

    const target =
      node.hasAttribute("tabindex") || node.matches(FOCUSABLE_SELECTOR)
        ? node
        : node.querySelector<HTMLElement>(FOCUSABLE_SELECTOR);

    target?.focus({ preventScroll: true });
  }, [item, nodes]);

  const value = useMemo(() => ({ item, register }), [item, register]);

  return (
    <SettingsHighlightContext.Provider value={value}>
      {children}
    </SettingsHighlightContext.Provider>
  );
}

export interface SettingsItemProps extends HTMLAttributes<HTMLDivElement> {
  /** Item id the settings route can target, such as `delete-database`. */
  itemId: string;
}

/** A settings item that participates in the section's highlight mechanism. */
export function SettingsItem({
  itemId,
  className,
  children,
  ...props
}: SettingsItemProps) {
  const context = useContext(SettingsHighlightContext);
  const register = context?.register;

  const ref = useCallback<RefCallback<HTMLDivElement>>(
    (node) => {
      if (!node || !register) {
        return;
      }

      return register(itemId, node);
    },
    [itemId, register],
  );

  const classes = [
    className,
    context?.item === itemId && "settings-highlighted",
  ]
    .filter(Boolean)
    .join(" ");

  return (
    <div ref={ref} className={classes} {...props}>
      {children}
    </div>
  );
}
