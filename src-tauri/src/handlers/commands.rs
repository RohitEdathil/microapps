use std::collections::BTreeMap;

use tauri::{AppHandle, Runtime, State, ipc::Invoke};

use crate::core::{context::Context, windows};
use crate::services::{
    apps::{self, App, AppSortColumn, LoadedApp},
    console::{self, ConsoleEventInput},
    database::{self, MigrationResult, QueryInput, QueryResult},
    editor::{self, Session},
    network::{
        self as network_service, NetworkDependency, NetworkDependencyResult, NetworkResponse,
    },
    package,
    settings::{self as app_settings, AppSettings},
};

/// Builds the invoke handler for every Tauri command.
pub fn handler<R: Runtime>() -> impl Fn(Invoke<R>) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        list_apps,
        get_app,
        load_app,
        open_app_window,
        open_settings_window,
        load_session,
        save_session,
        report_console_events,
        init_database,
        run_queries,
        http_request,
        http_check_dependencies,
        delete_app_database,
        get_app_settings,
        put_app_settings,
        create_app,
        update_app,
        delete_app,
        export_app,
        import_app,
        get_mcp_endpoint
    ]
}

/// Tauri command that exposes [`apps::list`] to the host UI.
#[tauri::command]
pub async fn list_apps(
    query: Option<String>,
    sort: Option<AppSortColumn>,
    descending: Option<bool>,
    context: State<'_, Context>,
) -> Result<Vec<App>, String> {
    apps::list(
        context.inner(),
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
    context: State<'_, Context>,
) -> Result<App, String> {
    apps::create(context.inner(), &name, &description)
        .await
        .map_err(|error| error.to_string())
}

/// Tauri command that updates an app's name and description.
#[tauri::command]
pub async fn update_app(
    app_id: String,
    name: String,
    description: String,
    context: State<'_, Context>,
) -> Result<App, String> {
    apps::update(context.inner(), &app_id, &name, &description)
        .await
        .map_err(|error| error.to_string())
}

/// Tauri command that permanently deletes an app and its files.
#[tauri::command]
pub async fn delete_app(app_id: String, context: State<'_, Context>) -> Result<(), String> {
    apps::delete(context.inner(), &app_id)
        .await
        .map_err(|error| error.to_string())
}

/// Tauri command that exports one app as a `.mapp` package.
#[tauri::command]
pub async fn export_app(
    app_id: String,
    include_data: bool,
    include_secrets: bool,
    destination: String,
    context: State<'_, Context>,
) -> Result<(), String> {
    package::export(
        context.inner(),
        &app_id,
        include_data,
        include_secrets,
        std::path::Path::new(&destination),
    )
    .await
    .map_err(|error| error.to_string())
}

/// Tauri command that installs an exported app package.
#[tauri::command]
pub async fn import_app(file_path: String, context: State<'_, Context>) -> Result<App, String> {
    let app_id = package::import(context.inner(), std::path::Path::new(&file_path))
        .await
        .map_err(|error| error.to_string())?;

    apps::load(context.inner(), &app_id, false)
        .await
        .map(|loaded| loaded.app)
        .map_err(|error| error.to_string())
}

/// Tauri command that loads one app and records the view.
#[tauri::command]
pub async fn load_app(app_id: String, context: State<'_, Context>) -> Result<LoadedApp, String> {
    apps::load(context.inner(), &app_id, true)
        .await
        .map_err(|error| error.to_string())
}

/// Tauri command that gets an app's metadata.
#[tauri::command]
pub async fn get_app(app_id: String, context: State<'_, Context>) -> Result<App, String> {
    apps::load(context.inner(), &app_id, false)
        .await
        .map(|loaded| loaded.app)
        .map_err(|error| error.to_string())
}

/// Tauri command that opens one app in its own window.
#[tauri::command]
pub async fn open_app_window<R: Runtime>(
    app_id: String,
    app_handle: AppHandle<R>,
    context: State<'_, Context>,
) -> Result<(), String> {
    let loaded = apps::load(context.inner(), &app_id, false)
        .await
        .map_err(|error| error.to_string())?;

    windows::open_app(&app_handle, &loaded.app).map_err(|error| error.to_string())
}

/// Tauri command that opens an app's settings window at a section and item.
#[tauri::command]
pub async fn open_settings_window<R: Runtime>(
    app_id: String,
    section: Option<String>,
    item: Option<String>,
    app_handle: AppHandle<R>,
    context: State<'_, Context>,
) -> Result<(), String> {
    let loaded = apps::load(context.inner(), &app_id, false)
        .await
        .map_err(|error| error.to_string())?;

    windows::open_settings(
        &app_handle,
        &loaded.app,
        section.as_deref(),
        item.as_deref(),
    )
    .map_err(|error| error.to_string())
}

/// Tauri command that returns the open edit session for an app.
#[tauri::command]
pub async fn load_session(
    app_id: String,
    context: State<'_, Context>,
) -> Result<LoadedApp, String> {
    let session = editor::get_session(context.inner(), &app_id)
        .await
        .map_err(|error| error.to_string())?;

    let loaded = apps::load(context.inner(), &app_id, false)
        .await
        .map_err(|error| error.to_string())?;

    Ok(LoadedApp {
        app: loaded.app,
        source_url: session.source_url,
    })
}

/// Tauri command that publishes the open edit session for an app.
#[tauri::command]
pub async fn save_session(app_id: String, context: State<'_, Context>) -> Result<Session, String> {
    let session = editor::save(context.inner(), &app_id)
        .await
        .map_err(|error| error.to_string())?;

    context.ui().refresh_list_page();

    Ok(session)
}

/// Tauri command that buffers console events from an open edit session.
#[tauri::command]
pub async fn report_console_events(
    app_id: String,
    events: Vec<ConsoleEventInput>,
    context: State<'_, Context>,
) -> Result<(), String> {
    console::report(context.inner(), &app_id, events).await;

    Ok(())
}

/// Tauri command that applies database migrations not run yet.
#[tauri::command]
pub async fn init_database(
    app_id: String,
    session: Option<bool>,
    migrations: Vec<String>,
    context: State<'_, Context>,
) -> Result<MigrationResult, String> {
    database::init(
        context.inner(),
        &app_id,
        session.unwrap_or(false),
        &migrations,
    )
    .await
    .map_err(|error| error.to_string())
}

/// Tauri command that runs SQL statements against an app's database.
#[tauri::command]
pub async fn run_queries(
    app_id: String,
    session: Option<bool>,
    queries: Vec<QueryInput>,
    transaction: Option<bool>,
    context: State<'_, Context>,
) -> Result<Vec<QueryResult>, String> {
    database::run_queries(
        context.inner(),
        &app_id,
        session.unwrap_or(false),
        false,
        queries,
        transaction.unwrap_or(true),
    )
    .await
    .map_err(|error| error.to_string())
}

/// Tauri command that sends an HTTP request for an app.
#[tauri::command]
pub async fn http_request(
    app_id: String,
    url: String,
    method: Option<String>,
    headers: Option<BTreeMap<String, String>>,
    body: Option<String>,
    context: State<'_, Context>,
) -> Result<NetworkResponse, String> {
    network_service::request(
        context.inner(),
        &app_id,
        method.as_deref().unwrap_or("GET"),
        &url,
        &headers.unwrap_or_default(),
        body.as_deref(),
    )
    .await
    .map_err(|error| error.to_string())
}

/// Tauri command that checks an app's network configuration dependencies.
#[tauri::command]
pub async fn http_check_dependencies(
    app_id: String,
    dependencies: Vec<NetworkDependency>,
    context: State<'_, Context>,
) -> Result<Vec<NetworkDependencyResult>, String> {
    network_service::check_dependencies(context.inner(), &app_id, &dependencies)
        .await
        .map_err(|error| error.to_string())
}

/// Tauri command that deletes an app's live database.
#[tauri::command]
pub async fn delete_app_database(
    app_id: String,
    context: State<'_, Context>,
) -> Result<bool, String> {
    let deleted = database::delete(context.inner(), &app_id, false)
        .await
        .map_err(|error| error.to_string())?;

    context.ui().refresh_app(&app_id);

    Ok(deleted)
}

/// Tauri command that reads an app's settings.
#[tauri::command]
pub async fn get_app_settings(
    app_id: String,
    context: State<'_, Context>,
) -> Result<AppSettings, String> {
    app_settings::get(context.inner(), &app_id, true)
        .await
        .map_err(|error| error.to_string())
}

/// Tauri command that replaces an app's settings.
#[tauri::command]
pub async fn put_app_settings(
    app_id: String,
    settings: AppSettings,
    context: State<'_, Context>,
) -> Result<AppSettings, String> {
    app_settings::put(context.inner(), &app_id, settings)
        .await
        .map_err(|error| error.to_string())
}

/// Tauri command that returns the MCP endpoint URL, if listening.
#[tauri::command]
pub async fn get_mcp_endpoint(context: State<'_, Context>) -> Result<Option<String>, String> {
    Ok(context.mcp_endpoint())
}
