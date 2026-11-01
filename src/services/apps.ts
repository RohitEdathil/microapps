import { invoke } from "@tauri-apps/api/core";

/** An installed micro app, as returned by the Rust `AppService`. */
export interface App {
  id: string;
  name: string;
  description: string;
  enabled_modules: string[];
}

/** Lists every app found in the apps directory of the data store. */
export function listApps(): Promise<App[]> {
  return invoke<App[]>("list_apps");
}
