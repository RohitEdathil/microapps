use std::{
    fs, io,
    path::{Path, PathBuf},
};

use log::warn;
use serde::{Deserialize, Serialize};

use crate::{config::Config, store::APPS_DIRECTORY};

/// File inside each app directory that describes the app.
const METADATA_FILE: &str = "metadata.json";

/// An installed micro app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct App {
    /// Directory name of the app.
    pub id: String,
    pub name: String,
    pub description: String,
    /// Modules enabled for this app.
    pub enabled_modules: Vec<String>,
}

/// Shape of an app's `metadata.json` file.
#[derive(Debug, Deserialize)]
struct AppMetadata {
    name: String,
    #[serde(default, rename = "desc", alias = "description")]
    description: String,
    #[serde(default)]
    modules: Vec<String>,
}

/// Service for reading apps from the data store.
pub struct AppService {
    apps_dir: PathBuf,
}

impl AppService {
    /// Creates a service that reads apps from `<data_dir>/apps`.
    pub fn new(config: &Config) -> Self {
        Self {
            apps_dir: config.data_dir.join(APPS_DIRECTORY),
        }
    }

    /// Lists every app that has a metadata file, sorted by name.
    pub fn list(&self) -> io::Result<Vec<App>> {
        if !self.apps_dir.is_dir() {
            warn!(
                "apps directory `{}` does not exist; returning an empty app list",
                self.apps_dir.display()
            );
            return Ok(Vec::new());
        }

        let mut apps = Vec::new();

        let entries = fs::read_dir(&self.apps_dir).map_err(|error| {
            warn!(
                "failed to read apps directory `{}`: {error}",
                self.apps_dir.display()
            );
            error
        })?;

        for entry in entries {
            let entry = entry.map_err(|error| {
                warn!(
                    "failed to read an entry in apps directory `{}`: {error}",
                    self.apps_dir.display()
                );
                error
            })?;
            let path = entry.path();

            if !path.is_dir() {
                warn!(
                    "skipping `{}`: entries in the apps directory must be directories",
                    path.display()
                );
                continue;
            }

            let metadata_path = path.join(METADATA_FILE);
            if !metadata_path.is_file() {
                warn!(
                    "skipping app directory `{}`: missing `{METADATA_FILE}`",
                    path.display()
                );
                continue;
            }

            let app = read_app(&path, &metadata_path)?;
            apps.push(app);
        }

        apps.sort_by_key(|app| app.name.to_lowercase());
        Ok(apps)
    }
}

fn read_app(app_dir: &Path, metadata_path: &Path) -> io::Result<App> {
    let Some(id) = app_dir.file_name().and_then(|name| name.to_str()) else {
        warn!(
            "skipping app directory `{}`: directory name is not valid UTF-8",
            app_dir.display()
        );
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("app directory `{}` has an invalid name", app_dir.display()),
        ));
    };

    let contents = fs::read_to_string(metadata_path).map_err(|error| {
        warn!(
            "failed to read metadata for app `{id}` from `{}`: {error}",
            metadata_path.display()
        );
        error
    })?;

    let metadata: AppMetadata = serde_json::from_str(&contents).map_err(|error| {
        warn!(
            "invalid metadata for app `{id}` in `{}`: {error}",
            metadata_path.display()
        );
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("invalid metadata for app `{id}`: {error}"),
        )
    })?;

    Ok(App {
        id: id.to_owned(),
        name: metadata.name,
        description: metadata.description,
        enabled_modules: metadata.modules,
    })
}
