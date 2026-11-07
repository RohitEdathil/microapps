use serde::Serialize;
use tauri::{Runtime, State, ipc::Invoke};

use crate::apps::{App, AppService};

/// Builds the invoke handler for every Tauri command.
///
/// New commands only need to be added to the `generate_handler!` list below.
pub fn handler<R: Runtime>() -> impl Fn(Invoke<R>) -> bool + Send + Sync + 'static {
    tauri::generate_handler![list_apps, load_app]
}

/// Tauri command that exposes [`AppService::list`] to the frontend.
#[tauri::command]
pub async fn list_apps(service: State<'_, AppService>) -> Result<Vec<App>, String> {
    service.list().await.map_err(|error| error.to_string())
}

/// An app together with the URL its sandboxed frontend is served from.
#[derive(Debug, Serialize)]
pub struct LoadedApp {
    pub app: App,
    pub frontend_url: String,
}

/// Tauri command that loads one app and resolves its frontend URL.
#[tauri::command]
pub async fn load_app(app_id: String, service: State<'_, AppService>) -> Result<LoadedApp, String> {
    let app = service
        .get(&app_id)
        .await
        .map_err(|error| error.to_string())?;
    let frontend_url = service
        .get_app_url(&app_id)
        .await
        .map_err(|error| error.to_string())?;

    Ok(LoadedApp { app, frontend_url })
}
