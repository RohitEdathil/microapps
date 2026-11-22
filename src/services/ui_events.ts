import { useEffect, useRef } from "react";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

/** Event the backend emits to ask the host UI to refresh. */
export const UI_CONTROL_EVENT = "microapps:ui-control";

/** Shape of every UI control event. */
export type UiControlEvent =
  | { type: "refreshListPage"; payload: Record<string, never> }
  | { type: "refreshApp"; payload: { appId: string } }
  | { type: "refreshSession"; payload: { appId: string } }
  | { type: "sessionSaved"; payload: { appId: string } };

/** Handlers bound to UI control events. */
export interface UiControlHandlers {
  refreshListPage?: () => void;
  refreshApp?: (appId: string) => void;
  refreshSession?: (appId: string) => void;
  sessionSaved?: (appId: string) => void;
}

/**
 * Binds callbacks to backend UI control events for the lifetime of a component.
 *
 * Callbacks are read from a ref so inline handler objects do not resubscribe.
 */
export function useBindControlEvent(handlers: UiControlHandlers) {
  const latest = useRef(handlers);

  useEffect(() => {
    latest.current = handlers;
  });

  useEffect(() => {
    let unlisten: UnlistenFn | undefined;
    let disposed = false;

    void listen<UiControlEvent>(UI_CONTROL_EVENT, (event) => {
      const { type, payload } = event.payload;

      switch (type) {
        case "refreshListPage":
          latest.current.refreshListPage?.();
          break;
        case "refreshApp":
          latest.current.refreshApp?.(payload.appId);
          break;
        case "refreshSession":
          latest.current.refreshSession?.(payload.appId);
          break;
        case "sessionSaved":
          latest.current.sessionSaved?.(payload.appId);
          break;
      }
    }).then((stop) => {
      if (disposed) {
        stop();
      } else {
        unlisten = stop;
      }
    });

    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);
}
