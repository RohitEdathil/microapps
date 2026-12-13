import { invoke } from "@tauri-apps/api/core";

import type { App } from "./apps";

/** Extension of an exported app package, a plain zip archive. */
export const PACKAGE_EXTENSION = "mapp";

/** Dialog filter for package files. */
export const PACKAGE_FILTER = {
  name: "Micro app package",
  extensions: [PACKAGE_EXTENSION],
};

/** Exports an app to `destination`, optionally with its data and secrets. */
export async function exportApp(
  appId: string,
  includeData: boolean,
  includeSecrets: boolean,
  destination: string,
): Promise<void> {
  await invoke<void>("export_app", {
    appId,
    includeData,
    includeSecrets,
    destination,
  });
}

/**
 * Imports a package file and returns the installed app.
 *
 * The backend validates the package before adding it to the app list.
 */
export async function importApp(filePath: string): Promise<App> {
  return await invoke<App>("import_app", { filePath });
}

/** Suggests a package filename for an app. */
export function packageFileName(appName: string): string {
  const safeName = appName
    .replace(/[<>:"/\\|?*\u0000-\u001f]/g, "-")
    .trim()
    .replace(/^\.+|\.+$/g, "")
    .slice(0, 80);

  return `${safeName || "app"}.${PACKAGE_EXTENSION}`;
}
