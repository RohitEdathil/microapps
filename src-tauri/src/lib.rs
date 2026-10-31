pub mod config;

use tauri::Manager;

use config::Config;

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let config = Config::load(app.handle())?;
            app.manage(config);
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running microapps");
}
