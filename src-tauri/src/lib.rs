pub mod core;
pub mod handlers;
pub mod services;

use std::error::Error;

use tauri::{Manager, Runtime, path::BaseDirectory};

use core::{config::Config, ui_controller::UiController};
use services::{apps::AppService, editor::EditorService};

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_log::Builder::new().build())
        .plugin(tauri_plugin_opener::init())
        .register_asynchronous_uri_scheme_protocol(
            core::file_server::SCHEME,
            core::file_server::serve,
        )
        .setup(setup)
        .invoke_handler(handlers::commands::handler())
        .run(tauri::generate_context!())
        .expect("error while running microapps");
}

fn setup<R: Runtime>(app: &mut tauri::App<R>) -> Result<(), Box<dyn Error>> {
    let config = Config::load(app.handle())?;
    core::store::initialize_store(&config.data_dir)?;
    let base_app_dir = app
        .path()
        .resolve("resources/base_app", BaseDirectory::Resource)?;
    app.path().resolve(
        core::file_server::PLATFORM_RESOURCE_PATH,
        BaseDirectory::Resource,
    )?;
    let editor_service = EditorService::new(&config);

    app.manage(AppService::new(
        &config,
        base_app_dir,
        editor_service.clone(),
    ));
    app.manage(editor_service);
    app.manage(UiController::new(app.handle().clone()));
    app.manage(core::mcp_server::McpEndpoint::default());
    core::mcp_server::spawn(app.handle().clone());
    app.manage(config);
    Ok(())
}
