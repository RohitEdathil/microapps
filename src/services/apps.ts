import { invoke } from "@tauri-apps/api/core";

/** An installed micro app, as returned by the Rust `AppService`. */
export interface App {
  id: string;
  name: string;
  description: string;
  last_viewed_at: number | null;
}

/** An app plus the URL its source is served from. */
export interface LoadedApp {
  app: App;
  source_url: string;
}

/** Lists every app found in the apps directory of the data store. */
export async function listApps(): Promise<App[]> {
  return await invoke<App[]>("list_apps");
}

/**
 * Creates a new app from the base app template.
 *
 * The backend generates the app id as `microapp:<uuid>`.
 */
export async function createApp(
  name: string,
  description: string,
): Promise<App> {
  return await invoke<App>("create_app", { name, description });
}

/** Updates an app's name and description. */
export async function updateApp(
  appId: string,
  name: string,
  description: string,
): Promise<App> {
  return await invoke<App>("update_app", { appId, name, description });
}

/** Permanently deletes an app and all of its files. */
export async function deleteApp(appId: string): Promise<void> {
  await invoke<void>("delete_app", { appId });
}

/**
 * Loads a single app and resolves the URL of its source.
 *
 * The URL points at the `microapp://` protocol handled by the Rust backend.
 */
export async function loadApp(appId: string): Promise<LoadedApp> {
  return await invoke<LoadedApp>("load_app", { appId });
}
