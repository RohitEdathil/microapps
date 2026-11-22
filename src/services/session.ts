import { invoke } from "@tauri-apps/api/core";

import type { LoadedApp } from "./apps";

/** An open draft editing session for an app. */
export interface Session {
  app_id: string;
  source_url: string;
}

/** Loads the open edit session for an app. */
export async function loadSession(appId: string): Promise<LoadedApp> {
  return await invoke<LoadedApp>("load_session", { appId });
}

/** Publishes the draft of an open edit session to the app. */
export async function saveSession(appId: string): Promise<Session> {
  return await invoke<Session>("save_session", { appId });
}
