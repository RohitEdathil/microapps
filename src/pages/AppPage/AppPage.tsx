import { useCallback, useEffect, useRef, useState } from "react";

import { loadApp, type LoadedApp } from "../../services/apps";
import { AppBridge } from "../../services/bridge";
import type { PageProps } from "../../router";
import "./AppPage.css";

function AppPage({ appId }: PageProps) {
  const [loaded, setLoaded] = useState<LoadedApp | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [frameLoaded, setFrameLoaded] = useState(false);
  const bridgeRef = useRef<AppBridge | null>(null);

  // Create the bridge before the iframe exists so an early
  // `microapps:ready` from the app can never be missed.
  useEffect(() => {
    const bridge = new AppBridge();
    bridgeRef.current = bridge;

    return () => {
      bridge.dispose();
      bridgeRef.current = null;
    };
  }, []);

  useEffect(() => {
    let cancelled = false;

    bridgeRef.current?.setApp(null);
    setLoaded(null);
    setError(null);
    setFrameLoaded(false);

    async function load() {
      try {
        const result = await loadApp(appId);

        if (!cancelled) {
          bridgeRef.current?.setApp(result.app);
          setLoaded(result);
        }
      } catch (cause) {
        if (!cancelled) {
          setError(String(cause));
        }
      }
    }

    void load();

    return () => {
      cancelled = true;
    };
  }, [appId]);

  const attachFrame = useCallback((frame: HTMLIFrameElement | null) => {
    bridgeRef.current?.attach(frame);
  }, []);

  if (error) {
    return (
      <main className="app-view app-view-error">
        <div className="app-view-error-content">
          <h1>Couldn’t load this app</h1>
          <p>{error}</p>
          <a className="app-view-link" href="#/list">
            Back to apps
          </a>
        </div>
      </main>
    );
  }

  if (!loaded) {
    return (
      <main className="app-view app-view-loading">
        <div className="app-view-status">
          <span className="spinner" aria-hidden="true" />
          <p>Loading app…</p>
        </div>
      </main>
    );
  }

  const { app, source_url: sourceUrl } = loaded;

  return (
    <main className="app-view">
      <header className="app-view-header">
        <div className="app-view-title">
          <a className="app-view-back" href="#/list" aria-label="Back to apps">
            <svg
              viewBox="0 0 24 24"
              width="15"
              height="15"
              fill="none"
              stroke="currentColor"
              strokeWidth="2"
              strokeLinecap="round"
              strokeLinejoin="round"
              aria-hidden="true"
            >
              <path d="m15 18-6-6 6-6" />
            </svg>
          </a>
          <h1>{app.name}</h1>
        </div>
      </header>

      <div className="app-view-frame">
        {!frameLoaded && (
          <div className="app-view-frame-loading" aria-live="polite">
            <span className="spinner" aria-hidden="true" />
            <span>Starting app…</span>
          </div>
        )}

        {/*
          The app source is untrusted code. The sandbox intentionally allows
          scripts but nothing else: no same-origin access, forms, popups,
          downloads, top navigation or host permissions.
        */}
        <iframe
          ref={attachFrame}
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

export default AppPage;
