import { useCallback, useEffect, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";

import Button from "../Button";
import type { App } from "../../services/apps";
import { AppBridge } from "../../services/bridge";
import "./AppView.css";

interface AppViewProps {
  /** App being shown. */
  app: App | null;
  /** URL serving the app source. */
  sourceUrl: string | null;
  /** Load error. */
  error: string | null;
  /** Error heading. */
  errorTitle: string;
  /** Loading text. */
  loadingLabel: string;
  /** Remounts the iframe when changed. */
  frameKey?: number;
  /** Buffers console events for the app's edit session. */
  reportConsole?: boolean;
}

/** Sandboxed view of an app's source. */
function AppView({
  app,
  sourceUrl,
  error,
  errorTitle,
  loadingLabel,
  frameKey = 0,
  reportConsole = false,
}: AppViewProps) {
  const [frameLoaded, setFrameLoaded] = useState(false);
  const bridgeRef = useRef<AppBridge | null>(null);

  // The bridge lives with the iframe and listens before its scripts run.
  const attachFrame = useCallback(
    (frame: HTMLIFrameElement | null) => {
      bridgeRef.current?.dispose();
      bridgeRef.current = null;

      if (!frame || !app) {
        return;
      }

      bridgeRef.current = new AppBridge({ app, frame, reportConsole });
    },
    [app, reportConsole],
  );

  // Reset the overlay when the iframe remounts.
  useEffect(() => {
    setFrameLoaded(false);
  }, [sourceUrl, frameKey]);

  if (error) {
    return (
      <main className="app-view app-view-error">
        <div className="app-view-error-content">
          <h1>{errorTitle}</h1>
          <p>{error}</p>
          <Button onClick={() => void getCurrentWindow().close()}>
            Close window
          </Button>
        </div>
      </main>
    );
  }

  if (!app || !sourceUrl) {
    return (
      <main className="app-view app-view-loading">
        <div className="app-view-status">
          <span className="app-view-spinner" aria-hidden="true" />
          <p>{loadingLabel}</p>
        </div>
      </main>
    );
  }

  return (
    <main className="app-view">
      <div className="app-view-frame">
        {!frameLoaded && (
          <div className="app-view-frame-loading" aria-live="polite">
            <span className="app-view-spinner" aria-hidden="true" />
            <span>Starting app…</span>
          </div>
        )}

        {/* Sandboxed app source; scripts only. */}
        <iframe
          ref={attachFrame}
          key={`${sourceUrl}-${frameKey}`}
          className="app-view-iframe"
          title={`${app.name} app`}
          src={sourceUrl}
          sandbox="allow-scripts"
          referrerPolicy="no-referrer"
          allow=""
          onLoad={() => setFrameLoaded(true)}
        />
      </div>
    </main>
  );
}

export default AppView;
