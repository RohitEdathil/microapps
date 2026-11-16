pub mod apps;
pub mod commands;
pub mod config;
pub mod source;
pub mod store;

use std::error::Error;

use tauri::{Manager, Runtime, path::BaseDirectory};

use apps::AppService;
use config::Config;

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_log::Builder::new().build())
        .plugin(tauri_plugin_opener::init())
        .register_asynchronous_uri_scheme_protocol(source::SCHEME, source::serve)
        .setup(setup)
        .invoke_handler(commands::handler())
        .run(tauri::generate_context!())
        .expect("error while running microapps");
}

fn setup<R: Runtime>(app: &mut tauri::App<R>) -> Result<(), Box<dyn Error>> {
    let config = Config::load(app.handle())?;
    store::initialize_store(&config.data_dir)?;
    let base_app_dir = app
        .path()
        .resolve("resources/base_app", BaseDirectory::Resource)?;
    app.manage(AppService::new(&config, base_app_dir));
    app.manage(config);
    Ok(())
}
