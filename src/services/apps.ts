import { invoke } from "@tauri-apps/api/core";

/** An installed micro app, as returned by the Rust `AppService`. */
export interface App {
  id: string;
  name: string;
  description: string;
  enabled_modules: string[];
}

/** An app plus the URL its sandboxed frontend is served from. */
export interface LoadedApp {
  app: App;
  frontend_url: string;
}

/** Lists every app found in the apps directory of the data store. */
export async function listApps(): Promise<App[]> {
  return await invoke<App[]>("list_apps");
}

/**
 * Loads a single app and resolves the URL of its frontend.
 *
 * The URL points at the `microapp://` protocol handled by the Rust backend.
 */
export async function loadApp(appId: string): Promise<LoadedApp> {
  return await invoke<LoadedApp>("load_app", { appId });
}
