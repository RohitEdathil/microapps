import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";

import { CloseIcon } from "../../icons";
import Button from "../Button";
import "./Toast.css";

export type ToastKind = "status" | "error";

export interface ToastOptions {
  kind?: ToastKind;
  /** Milliseconds before the toast dismisses itself. `0` keeps it open. */
  duration?: number;
}

interface ToastRecord {
  id: number;
  message: ReactNode;
  kind: ToastKind;
  duration: number;
}

interface ToastContextValue {
  showToast: (message: ReactNode, options?: ToastOptions) => void;
}

const ToastContext = createContext<ToastContextValue | null>(null);

const DEFAULT_DURATION: Record<ToastKind, number> = {
  status: 4000,
  error: 8000,
};

/** Shows transient status and error notifications from anywhere in the app. */
export function useToast(): ToastContextValue {
  const context = useContext(ToastContext);

  if (!context) {
    throw new Error("useToast must be used within a ToastProvider");
  }

  return context;
}

export function ToastProvider({ children }: { children: ReactNode }) {
  const [toasts, setToasts] = useState<ToastRecord[]>([]);
  const nextId = useRef(0);
  const timers = useRef(new Map<number, ReturnType<typeof setTimeout>>());

  const dismissToast = useCallback((id: number) => {
    const timer = timers.current.get(id);

    if (timer !== undefined) {
      clearTimeout(timer);
      timers.current.delete(id);
    }

    setToasts((current) => current.filter((toast) => toast.id !== id));
  }, []);

  const showToast = useCallback(
    (message: ReactNode, options: ToastOptions = {}) => {
      const kind = options.kind ?? "status";
      const duration = options.duration ?? DEFAULT_DURATION[kind];
      const id = nextId.current++;

      setToasts((current) => [...current, { id, message, kind, duration }]);

      if (duration > 0) {
        timers.current.set(
          id,
          setTimeout(() => dismissToast(id), duration),
        );
      }
    },
    [dismissToast],
  );

  useEffect(() => {
    const activeTimers = timers.current;

    return () => {
      activeTimers.forEach((timer) => clearTimeout(timer));
      activeTimers.clear();
    };
  }, []);

  const value = useMemo(() => ({ showToast }), [showToast]);

  return (
    <ToastContext.Provider value={value}>
      {children}

      <div className="toast-region">
        {toasts.map((toast) => {
          const isError = toast.kind === "error";

          return (
            <div
              key={toast.id}
              className={`toast toast-${toast.kind}`}
              role={isError ? "alert" : "status"}
            >
              <p className="toast-message">{toast.message}</p>
              <Button
                variant="secondary"
                size="compact"
                className="toast-dismiss"
                aria-label="Dismiss notification"
                onClick={() => dismissToast(toast.id)}
              >
                <CloseIcon />
              </Button>
            </div>
          );
        })}
      </div>
    </ToastContext.Provider>
  );
}

export default ToastProvider;
