use std::{fs, io, path::Path};

/// Sub directories that make up the data store.
const SUB_DIRECTORIES: &[&str] = &["apps"];

/// Ensures every expected sub directory exists under `data_store_path`,
/// creating any that are missing.
pub fn initialize_store(data_store_path: &Path) -> io::Result<()> {
    for sub_directory in SUB_DIRECTORIES {
        fs::create_dir_all(data_store_path.join(sub_directory))?;
    }

    Ok(())
}