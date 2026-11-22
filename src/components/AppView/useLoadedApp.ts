import { useEffect, useState } from "react";

import type { LoadedApp } from "../../services/apps";

/**
 * Loads an app or session for a window and refetches when `appId` changes.
 */
export function useLoadedApp(
  appId: string,
  load: (appId: string) => Promise<LoadedApp>,
) {
  const [loaded, setLoaded] = useState<LoadedApp | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;

    setLoaded(null);
    setError(null);

    async function run() {
      try {
        const result = await load(appId);

        if (!cancelled) {
          setLoaded(result);
        }
      } catch (cause) {
        if (!cancelled) {
          setError(String(cause));
        }
      }
    }

    void run();

    return () => {
      cancelled = true;
    };
  }, [appId, load]);

  return { loaded, error };
}
