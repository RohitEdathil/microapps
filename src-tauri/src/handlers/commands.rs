use tauri::{AppHandle, Runtime, State, ipc::Invoke};

use crate::core::{mcp_server::McpEndpoint, ui_controller::UiController, windows};
use crate::services::{
    apps::{App, AppService, AppSortColumn, LoadedApp},
    editor::{EditorService, Session},
};

/// Builds the invoke handler for every Tauri command.
///
/// New commands only need to be added to the `generate_handler!` list below.
pub fn handler<R: Runtime>() -> impl Fn(Invoke<R>) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        list_apps,
        load_app,
        open_app_window,
        load_session,
        save_session,
        create_app,
        update_app,
        delete_app,
        get_mcp_endpoint
    ]
}

/// Tauri command that exposes [`AppService::list`] to the host UI.
#[tauri::command]
pub async fn list_apps(
    query: Option<String>,
    sort: Option<AppSortColumn>,
    descending: Option<bool>,
    service: State<'_, AppService>,
) -> Result<Vec<App>, String> {
    service
        .list(
            query.as_deref().unwrap_or_default(),
            sort.unwrap_or_default(),
            descending.unwrap_or(false),
        )
        .await
        .map_err(|error| error.to_string())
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

/// Tauri command that loads one app and records the view.
#[tauri::command]
pub async fn load_app(app_id: String, service: State<'_, AppService>) -> Result<LoadedApp, String> {
    service
        .load(&app_id, true)
        .await
        .map_err(|error| error.to_string())
}

/// Tauri command that opens one app in its own window.
#[tauri::command]
pub async fn open_app_window<R: Runtime>(
    app_id: String,
    app_handle: AppHandle<R>,
    service: State<'_, AppService>,
) -> Result<(), String> {
    let loaded = service
        .load(&app_id, false)
        .await
        .map_err(|error| error.to_string())?;

    windows::open_app(&app_handle, &loaded.app).map_err(|error| error.to_string())
}

/// Tauri command that returns the open edit session for an app.
#[tauri::command]
pub async fn load_session(
    app_id: String,
    apps: State<'_, AppService>,
    editor: State<'_, EditorService>,
) -> Result<LoadedApp, String> {
    let session = editor
        .get_session(&app_id)
        .await
        .map_err(|error| error.to_string())?;

    let loaded = apps
        .load(&app_id, false)
        .await
        .map_err(|error| error.to_string())?;

    Ok(LoadedApp {
        app: loaded.app,
        source_url: session.source_url,
    })
}

/// Tauri command that publishes the open edit session for an app.
#[tauri::command]
pub async fn save_session(
    app_id: String,
    apps: State<'_, AppService>,
    editor: State<'_, EditorService>,
    ui: State<'_, UiController>,
) -> Result<Session, String> {
    let session = editor
        .save(&apps, &app_id)
        .await
        .map_err(|error| error.to_string())?;

    ui.refresh_list_page();

    Ok(session)
}

/// Tauri command that returns the running MCP server's endpoint URL.
///
/// Returns `None` when the server is not listening, for example because its
/// port was already in use at startup.
#[tauri::command]
pub async fn get_mcp_endpoint(endpoint: State<'_, McpEndpoint>) -> Result<Option<String>, String> {
    Ok(endpoint.url())
}
