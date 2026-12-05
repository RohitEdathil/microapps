import { invoke } from "@tauri-apps/api/core";

/** An installed micro app, as returned by the Rust `AppService`. */
export interface App {
  id: string;
  name: string;
  description: string;
  banner_url: string | null;
  last_viewed_at: number | null;
}

/** An app plus the URL its source is served from. */
export interface LoadedApp {
  app: App;
  source_url: string;
}

/** Column the app list can be sorted by. */
export type AppSortColumn = "name" | "last-viewed";

/**
 * Lists apps from the data store, filtered by `query` and ordered by `sort`.
 */
export async function listApps(
  query: string,
  sort: AppSortColumn,
  descending: boolean,
): Promise<App[]> {
  return await invoke<App[]>("list_apps", { query, sort, descending });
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

/** Gets an app's metadata. */
export async function getApp(appId: string): Promise<App> {
  return await invoke<App>("get_app", { appId });
}

/**
 * Opens an app in its own window.
 *
 * Reuses the app's window and brings it forward when it is already open.
 */
export async function openAppWindow(appId: string): Promise<void> {
  await invoke<void>("open_app_window", { appId });
}

/** Opens an app's settings window, reusing it when already open. */
export async function openSettingsWindow(
  appId: string,
  section?: string,
  item?: string,
): Promise<void> {
  await invoke<void>("open_settings_window", { appId, section, item });
}
