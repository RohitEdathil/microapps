use tauri::{Runtime, State, ipc::Invoke};

use crate::apps::{App, AppService};

/// Builds the invoke handler for every Tauri command.
///
/// New commands only need to be added to the `generate_handler!` list below.
pub fn handler<R: Runtime>() -> impl Fn(Invoke<R>) -> bool + Send + Sync + 'static {
    tauri::generate_handler![list_apps]
}

/// Tauri command that exposes [`AppService::list`] to the frontend.
#[tauri::command]
pub fn list_apps(service: State<'_, AppService>) -> Result<Vec<App>, String> {
    service.list().map_err(|error| error.to_string())
}
