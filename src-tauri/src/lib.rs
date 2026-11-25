pub mod core;
pub mod handlers;
pub mod services;

use std::error::Error;

use tauri::{Manager, Runtime, path::BaseDirectory};

use core::{context::Context, ui_controller::UiController};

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
    app.path().resolve(
        core::file_server::PLATFORM_RESOURCE_PATH,
        BaseDirectory::Resource,
    )?;

    let context = Context::load(app.handle(), UiController::new(app.handle().clone()))?;
    core::store::initialize_store(context.data_dir())?;

    app.manage(context);
    core::mcp_server::spawn(app.handle().clone());
    Ok(())
}
