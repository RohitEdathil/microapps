import { useCallback, useState } from "react";

import AppView, { useLoadedApp } from "../../components/AppView";
import { loadSession, saveSession } from "../../services/session";
import { useBindControlEvent } from "../../services/ui_events";
import type { PageProps } from "../../router";
import SessionToolbar from "./components/SessionToolbar";

function SessionPage({ appId }: PageProps) {
  const [saved, setSaved] = useState(true);
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState<string | null>(null);
  const [frameKey, setFrameKey] = useState(0);
  const { loaded, error } = useLoadedApp(appId, loadSession);

  const reloadFrame = useCallback(() => {
    setFrameKey((key) => key + 1);
  }, []);

  // Draft changes and saves can happen through MCP, so the backend tells every
  // open window to reload the draft.
  useBindControlEvent({
    refreshSession: (changedAppId) => {
      if (changedAppId === appId) {
        setSaved(false);
        reloadFrame();
      }
    },
    sessionSaved: (changedAppId) => {
      if (changedAppId === appId) {
        setSaved(true);
        setSaveError(null);
        reloadFrame();
      }
    },
  });

  const handleSave = useCallback(async () => {
    setSaving(true);
    setSaveError(null);

    try {
      await saveSession(appId);
      setSaved(true);
    } catch (cause) {
      setSaved(false);
      setSaveError(String(cause));
    } finally {
      setSaving(false);
    }
  }, [appId]);

  return (
    <div className="app-window">
      {loaded && (
        <SessionToolbar
          saved={saved}
          saving={saving}
          saveError={saveError}
          onSave={() => void handleSave()}
        />
      )}

      <AppView
        app={loaded?.app ?? null}
        sourceUrl={loaded?.source_url ?? null}
        error={error}
        errorTitle="Couldn’t load this session"
        loadingLabel="Loading session…"
        frameKey={frameKey}
        reportConsole
      />
    </div>
  );
}

export default SessionPage;
