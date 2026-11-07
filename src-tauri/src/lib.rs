pub mod apps;
pub mod commands;
pub mod config;
pub mod frontend;
pub mod store;

use std::error::Error;

use tauri::{Manager, Runtime};

use apps::AppService;
use config::Config;

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_log::Builder::new().build())
        .plugin(tauri_plugin_opener::init())
        .register_asynchronous_uri_scheme_protocol(frontend::SCHEME, frontend::serve)
        .setup(setup)
        .invoke_handler(commands::handler())
        .run(tauri::generate_context!())
        .expect("error while running microapps");
}

fn setup<R: Runtime>(app: &mut tauri::App<R>) -> Result<(), Box<dyn Error>> {
    let config = Config::load(app.handle())?;
    store::initialize_store(&config.data_dir)?;
    app.manage(AppService::new(&config));
    app.manage(config);
    Ok(())
}
