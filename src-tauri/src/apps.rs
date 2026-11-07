use std::{
    io,
    path::{Path, PathBuf},
};

use log::warn;
use serde::{Deserialize, Serialize};
use tokio::fs;

use crate::{config::Config, frontend, store::APPS_DIRECTORY};

/// File inside each app directory that describes the app.
const METADATA_FILE: &str = "metadata.json";

/// Directory inside an app that holds the generated source code.
const SOURCE_DIRECTORY: &str = "src";

/// Directory inside an app's source tree that holds its frontend.
const FRONTEND_DIRECTORY: &str = "frontend";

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
    pub async fn list(&self) -> io::Result<Vec<App>> {
        if !is_dir(&self.apps_dir).await {
            warn!(
                "apps directory `{}` does not exist; returning an empty app list",
                self.apps_dir.display()
            );
            return Ok(Vec::new());
        }

        let mut apps = Vec::new();

        let mut entries = fs::read_dir(&self.apps_dir).await.map_err(|error| {
            warn!(
                "failed to read apps directory `{}`: {error}",
                self.apps_dir.display()
            );
            error
        })?;

        while let Some(entry) = entries.next_entry().await.map_err(|error| {
            warn!(
                "failed to read an entry in apps directory `{}`: {error}",
                self.apps_dir.display()
            );
            error
        })? {
            let path = entry.path();

            if !is_dir(&path).await {
                warn!(
                    "skipping `{}`: entries in the apps directory must be directories",
                    path.display()
                );
                continue;
            }

            let Some(id) = path.file_name().and_then(|name| name.to_str()) else {
                warn!(
                    "skipping app directory `{}`: directory name is not valid UTF-8",
                    path.display()
                );
                continue;
            };

            if !is_valid_app_id(id) {
                warn!(
                    "skipping app directory `{}`: `{id}` is not a valid app id",
                    path.display()
                );
                continue;
            }

            let metadata_path = path.join(METADATA_FILE);
            if !is_file(&metadata_path).await {
                warn!(
                    "skipping app directory `{}`: missing `{METADATA_FILE}`",
                    path.display()
                );
                continue;
            }

            let app = read_app(&path, &metadata_path).await?;
            apps.push(app);
        }

        apps.sort_by_key(|app| app.name.to_lowercase());
        Ok(apps)
    }

    /// Reads a single app by its directory name.
    pub async fn get(&self, id: &str) -> io::Result<App> {
        let app_dir = self.app_dir(id)?;
        let metadata_path = app_dir.join(METADATA_FILE);

        if !is_file(&metadata_path).await {
            warn!(
                "app `{id}` not found: missing `{}`",
                metadata_path.display()
            );
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("app `{id}` not found"),
            ));
        }

        read_app(&app_dir, &metadata_path).await
    }

    /// Absolute directory that contains an app's frontend files.
    pub fn frontend_dir(&self, id: &str) -> io::Result<PathBuf> {
        Ok(self
            .app_dir(id)?
            .join(SOURCE_DIRECTORY)
            .join(FRONTEND_DIRECTORY))
    }

    /// Resolves the URL of an app's frontend, verifying that it exists.
    pub async fn get_app_url(&self, id: &str) -> io::Result<String> {
        let index_path = self.frontend_dir(id)?.join(frontend::INDEX_FILE);

        if !is_file(&index_path).await {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!(
                    "app `{id}` has no frontend (expected `{}`)",
                    index_path.display()
                ),
            ));
        }

        Ok(frontend::build_frontend_url(id))
    }

    /// Resolves an app id to its directory, rejecting ids that could escape
    /// the apps directory.
    fn app_dir(&self, id: &str) -> io::Result<PathBuf> {
        if !is_valid_app_id(id) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("invalid app id `{id}`"),
            ));
        }

        Ok(self.apps_dir.join(id))
    }
}

/// App ids are directory names and URL path segments, so they are restricted
/// to ASCII letters, digits, and `-`, `.`, `_`, `~`.
// TODO: move this validation into the app creation flow so reads can trust
// the id instead of re-checking it on every access.
fn is_valid_app_id(id: &str) -> bool {
    !id.is_empty()
        && id != "."
        && id != ".."
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_' | '~'))
}

async fn is_dir(path: &Path) -> bool {
    fs::metadata(path)
        .await
        .map(|metadata| metadata.is_dir())
        .unwrap_or(false)
}

async fn is_file(path: &Path) -> bool {
    fs::metadata(path)
        .await
        .map(|metadata| metadata.is_file())
        .unwrap_or(false)
}

async fn read_app(app_dir: &Path, metadata_path: &Path) -> io::Result<App> {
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

    let contents = fs::read_to_string(metadata_path).await.map_err(|error| {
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
