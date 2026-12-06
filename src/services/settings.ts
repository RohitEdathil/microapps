import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

/** Database-related app settings. */
export interface DatabaseSettings {
  /** Whether the agent may read and modify the app's live database. */
  agent_live_data_access_allowed: boolean;
}

/** A secret the app may substitute into request headers. */
export interface NetworkSecret {
  /** Name referenced by `{{secret:name}}` placeholders. */
  name: string;
  /** Secret value, only shown in the host UI. */
  value: string;
}

/** An allowed host and the secrets that may be sent to it. */
export interface NetworkDomain {
  /** Host the app and agent may request, including a leading `*.` pattern. */
  domain: string;
  /** Secrets the app may substitute into request headers for this host. */
  secrets: NetworkSecret[];
}

/** Network-related app settings. */
export interface NetworkSettings {
  /** Hosts the app may request, each with the secrets allowed for it. */
  domains: NetworkDomain[];
}

/** User-controlled settings for one app. */
export interface AppSettings {
  database: DatabaseSettings;
  network: NetworkSettings;
}

/** Reads an app's settings. */
export async function getAppSettings(appId: string): Promise<AppSettings> {
  return await invoke<AppSettings>("get_app_settings", { appId });
}

/** Replaces an app's settings. */
export async function putAppSettings(
  appId: string,
  settings: AppSettings,
): Promise<AppSettings> {
  return await invoke<AppSettings>("put_app_settings", { appId, settings });
}

/**
 * Loads an app's settings and writes updates to the backend.
 *
 * Saves are optimistic and roll back when the write fails.
 */
export function useAppSettings(appId: string) {
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;

    async function load() {
      setLoading(true);
      setError(null);

      try {
        const loaded = await getAppSettings(appId);

        if (!cancelled) {
          setSettings(loaded);
        }
      } catch (cause) {
        if (!cancelled) {
          setError(String(cause));
        }
      } finally {
        if (!cancelled) {
          setLoading(false);
        }
      }
    }

    void load();

    return () => {
      cancelled = true;
    };
  }, [appId]);

  async function save(next: AppSettings): Promise<AppSettings> {
    if (settings === null) {
      throw new Error("settings are not loaded");
    }

    const previous = settings;
    setSettings(next);
    setSaving(true);

    try {
      const saved = await putAppSettings(appId, next);
      setSettings(saved);
      return saved;
    } catch (cause) {
      setSettings(previous);
      throw cause;
    } finally {
      setSaving(false);
    }
  }

  return { settings, loading, saving, error, save };
}
