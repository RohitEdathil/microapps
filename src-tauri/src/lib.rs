pub mod config;
pub mod store;

use std::error::Error;

use tauri::{Manager, Runtime};

use config::Config;

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(setup)
        .run(tauri::generate_context!())
        .expect("error while running microapps");
}

fn setup<R: Runtime>(app: &mut tauri::App<R>) -> Result<(), Box<dyn Error>> {
    let config = Config::load(app.handle())?;
    store::initialize_store(&config.data_dir)?;
    app.manage(config);
    Ok(())
}
