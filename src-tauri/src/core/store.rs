use std::{fs, io, path::Path};

/// Directory under the data directory that contains one directory per app.
pub const APPS_DIRECTORY: &str = "apps";

/// Directory under the data directory that holds one draft per app.
pub const SESSIONS_DIRECTORY: &str = "sessions";

/// Sub directories that make up the data store.
const SUB_DIRECTORIES: &[&str] = &[APPS_DIRECTORY, SESSIONS_DIRECTORY];

/// Ensures every expected sub directory exists under `data_store_path`,
/// creating any that are missing.
pub fn initialize_store(data_store_path: &Path) -> io::Result<()> {
    for sub_directory in SUB_DIRECTORIES {
        fs::create_dir_all(data_store_path.join(sub_directory))?;
    }

    Ok(())
}
