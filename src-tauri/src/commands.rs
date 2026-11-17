use serde::Serialize;
use tauri::{Runtime, State, ipc::Invoke};

use crate::apps::{App, AppService};

/// Builds the invoke handler for every Tauri command.
///
/// New commands only need to be added to the `generate_handler!` list below.
pub fn handler<R: Runtime>() -> impl Fn(Invoke<R>) -> bool + Send + Sync + 'static {
    tauri::generate_handler![list_apps, load_app, create_app, update_app, delete_app]
}

/// Tauri command that exposes [`AppService::list`] to the host UI.
#[tauri::command]
pub async fn list_apps(service: State<'_, AppService>) -> Result<Vec<App>, String> {
    service.list().await.map_err(|error| error.to_string())
}

/// Tauri command that creates a new app from the base app template.
#[tauri::command]
pub async fn create_app(
    name: String,
    description: String,
    service: State<'_, AppService>,
) -> Result<App, String> {
    service
        .create(&name, &description)
        .await
        .map_err(|error| error.to_string())
}

/// Tauri command that updates an app's name and description.
#[tauri::command]
pub async fn update_app(
    app_id: String,
    name: String,
    description: String,
    service: State<'_, AppService>,
) -> Result<App, String> {
    service
        .update(&app_id, &name, &description)
        .await
        .map_err(|error| error.to_string())
}

/// Tauri command that permanently deletes an app and its files.
#[tauri::command]
pub async fn delete_app(app_id: String, service: State<'_, AppService>) -> Result<(), String> {
    service
        .delete(&app_id)
        .await
        .map_err(|error| error.to_string())
}

/// An app together with the URL its source is served from.
#[derive(Debug, Serialize)]
pub struct LoadedApp {
    pub app: App,
    pub source_url: String,
}

/// Tauri command that loads one app and resolves its source URL.
#[tauri::command]
pub async fn load_app(app_id: String, service: State<'_, AppService>) -> Result<LoadedApp, String> {
    let app = service
        .get(&app_id)
        .await
        .map_err(|error| error.to_string())?;
    let source_url = service
        .get_app_url(&app_id)
        .await
        .map_err(|error| error.to_string())?;

    Ok(LoadedApp { app, source_url })
}
