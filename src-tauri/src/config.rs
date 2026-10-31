use std::env;
use std::path::PathBuf;

use tauri::{AppHandle, Manager, Runtime};

const DATA_DIR_ENV: &str = "MICROAPPS_DATA_DIR";

#[derive(Debug, Clone)]
pub struct Config {
    pub data_dir: PathBuf,
}

impl Config {
    /// Platform default, overridable with `MICROAPPS_DATA_DIR`.
    pub fn load<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Self> {
        let data_dir = match env::var_os(DATA_DIR_ENV) {
            Some(dir) => PathBuf::from(dir),
            None => app.path().app_data_dir()?,
        };

        Ok(Self { data_dir })
    }
}
