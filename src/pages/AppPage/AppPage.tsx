import { useState } from "react";

import AppView, { useLoadedApp } from "../../components/AppView";
import { loadApp } from "../../services/apps";
import { useBindControlEvent } from "../../services/ui_events";
import type { PageProps } from "../../router";

function AppPage({ appId }: PageProps) {
  const [frameKey, setFrameKey] = useState(0);
  const { loaded, error } = useLoadedApp(appId, loadApp);

  // Reload the app source when the backend reports a change.
  useBindControlEvent({
    refreshApp: (changedAppId) => {
      if (changedAppId === appId) {
        setFrameKey((key) => key + 1);
      }
    },
  });

  return (
    <div className="app-window">
      <AppView
        app={loaded?.app ?? null}
        sourceUrl={loaded?.source_url ?? null}
        error={error}
        errorTitle="Couldn’t load this app"
        loadingLabel="Loading app…"
        frameKey={frameKey}
      />
    </div>
  );
}

export default AppPage;
