use std::{
    io,
    path::{Path, PathBuf},
};

use log::warn;
use serde::{Deserialize, Serialize};
use tokio::fs;

use crate::{config::Config, source, store::APPS_DIRECTORY};

/// File inside each app directory that describes the app.
const METADATA_FILE: &str = "metadata.json";

/// Directory inside an app that holds the generated source code.
const SOURCE_DIRECTORY: &str = "src";

/// Longest app id generated from a name. Keeps ids well below filesystem
/// name limits even after a uniqueness suffix is added.
const MAX_APP_ID_LENGTH: usize = 64;

/// An installed micro app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct App {
    /// Directory name of the app.
    pub id: String,
    pub name: String,
    pub description: String,
}

/// Shape of an app's `metadata.json` file.
#[derive(Debug, Deserialize)]
struct AppMetadata {
    name: String,
    #[serde(default, rename = "desc", alias = "description")]
    description: String,
}

/// Shape written to a new app's `metadata.json` file.
#[derive(Debug, Serialize)]
struct NewAppMetadata<'a> {
    name: &'a str,
    desc: &'a str,
}

/// Service for reading and creating apps in the data store.
pub struct AppService {
    apps_dir: PathBuf,
    base_app_dir: PathBuf,
}

impl AppService {
    /// Creates an app service backed by the configured data store and base app
    /// template.
    pub fn new(config: &Config, base_app_dir: impl Into<PathBuf>) -> Self {
        Self {
            apps_dir: config.data_dir.join(APPS_DIRECTORY),
            base_app_dir: base_app_dir.into(),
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

    /// Creates a new app by copying the base app and writing its metadata.
    ///
    /// The app id is derived from `name` and made unique by adding a numeric
    /// suffix. If copying fails, the partially created app directory is
    /// removed so it never shows up in the app list.
    pub async fn create(&self, name: &str, description: &str) -> io::Result<App> {
        let name = name.trim();
        let description = description.trim();

        if name.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "app name cannot be empty",
            ));
        }

        if !is_dir(&self.base_app_dir).await {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!(
                    "base app directory `{}` does not exist",
                    self.base_app_dir.display()
                ),
            ));
        }

        let app_id = app_id_from_name(name);
        if !is_valid_app_id(&app_id) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("derived an invalid app id `{app_id}`"),
            ));
        }

        let (id, app_dir) = self.reserve_app_dir(&app_id).await?;

        if let Err(error) = self.populate_app(&app_dir, name, description).await {
            if let Err(cleanup_error) = fs::remove_dir_all(&app_dir).await {
                warn!(
                    "failed to clean up incomplete app `{}`: {cleanup_error}",
                    app_dir.display()
                );
            }

            return Err(error);
        }

        Ok(App {
            id,
            name: name.to_owned(),
            description: description.to_owned(),
        })
    }

    /// Reserves a new app directory, adding a numeric suffix until the id is
    /// unique.
    async fn reserve_app_dir(&self, base_id: &str) -> io::Result<(String, PathBuf)> {
        let mut suffix = 1;

        loop {
            let id = if suffix == 1 {
                base_id.to_owned()
            } else {
                format!("{base_id}-{suffix}")
            };
            let app_dir = self.apps_dir.join(&id);

            match fs::create_dir(&app_dir).await {
                Ok(()) => return Ok((id, app_dir)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => suffix += 1,
                Err(error) => return Err(error),
            }
        }
    }

    /// Copies the base app into an already reserved directory and writes the
    /// supplied metadata.
    async fn populate_app(&self, app_dir: &Path, name: &str, description: &str) -> io::Result<()> {
        copy_dir_all(&self.base_app_dir, app_dir).await?;

        let metadata = NewAppMetadata {
            name,
            desc: description,
        };
        let contents = serde_json::to_string_pretty(&metadata)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;

        fs::write(app_dir.join(METADATA_FILE), contents).await
    }

    /// Deletes an app and every file in its directory.
    pub async fn delete(&self, id: &str) -> io::Result<()> {
        let app_dir = self.app_dir(id)?;

        if !is_dir(&app_dir).await {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("app `{id}` not found"),
            ));
        }

        fs::remove_dir_all(app_dir).await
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

    /// Absolute directory that contains an app's source files.
    pub fn source_dir(&self, id: &str) -> io::Result<PathBuf> {
        Ok(self.app_dir(id)?.join(SOURCE_DIRECTORY))
    }

    /// Resolves the URL of an app's source, verifying that it exists.
    pub async fn get_app_url(&self, id: &str) -> io::Result<String> {
        let index_path = self.source_dir(id)?.join(source::INDEX_FILE);

        if !is_file(&index_path).await {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!(
                    "app `{id}` has no source (expected `{}`)",
                    index_path.display()
                ),
            ));
        }

        Ok(source::build_source_url(id))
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
fn is_valid_app_id(id: &str) -> bool {
    !id.is_empty()
        && id != "."
        && id != ".."
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_' | '~'))
}

/// Derives a URL- and filesystem-safe app id from a display name.
///
/// Non-alphanumeric characters become single dashes, the id is lowercased, and
/// names with no usable characters fall back to `app`.
fn app_id_from_name(name: &str) -> String {
    let mut id = String::new();
    let mut pending_dash = false;

    for character in name.chars() {
        if character.is_ascii_alphanumeric() {
            if pending_dash && !id.is_empty() {
                id.push('-');
            }
            pending_dash = false;
            id.push(character.to_ascii_lowercase());
        } else {
            pending_dash = true;
        }
    }

    if id.len() > MAX_APP_ID_LENGTH {
        id.truncate(MAX_APP_ID_LENGTH);
        while id.ends_with('-') {
            id.pop();
        }
    }

    if id.is_empty() { "app".to_owned() } else { id }
}

/// Recursively copies the contents of `source` into `target`.
///
/// The whole tree is copied on one blocking thread rather than one
/// `spawn_blocking` hop per entry, as `tokio::fs` would do.
async fn copy_dir_all(source: &Path, target: &Path) -> io::Result<()> {
    let source = source.to_path_buf();
    let target = target.to_path_buf();

    tokio::task::spawn_blocking(move || copy_dir_all_blocking(&source, &target))
        .await
        .map_err(io::Error::other)?
}

/// Blocking body of [`copy_dir_all`].
fn copy_dir_all_blocking(source: &Path, target: &Path) -> io::Result<()> {
    std::fs::create_dir_all(target)?;

    for entry in std::fs::read_dir(source)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let entry_path = entry.path();
        let entry_target = target.join(entry.file_name());

        if file_type.is_dir() {
            copy_dir_all_blocking(&entry_path, &entry_target)?;
        } else if file_type.is_file() {
            std::fs::copy(&entry_path, &entry_target)?;
        } else {
            warn!(
                "skipping `{}`: unsupported file type in base app",
                entry_path.display()
            );
        }
    }

    Ok(())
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
    })
}

#[cfg(test)]
mod tests {
    use std::{
        fs as std_fs,
        path::PathBuf,
        time::{SystemTime, UNIX_EPOCH},
    };

    use super::*;

    fn temp_data_dir() -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock before unix epoch")
            .as_nanos();

        std::env::temp_dir().join(format!(
            "microapps-apps-test-{}-{stamp}",
            std::process::id()
        ))
    }

    fn write_base_app(base_app_dir: &Path) {
        std_fs::create_dir_all(base_app_dir.join(SOURCE_DIRECTORY)).expect("create base src");
        std_fs::write(base_app_dir.join(METADATA_FILE), r#"{"name":"New App"}"#)
            .expect("write base metadata");
        std_fs::write(
            base_app_dir.join(SOURCE_DIRECTORY).join("index.html"),
            "<h1>New App</h1>",
        )
        .expect("write base index");
        std_fs::write(
            base_app_dir.join(SOURCE_DIRECTORY).join("bridge.js"),
            "// bridge",
        )
        .expect("write base bridge");
    }

    #[test]
    fn creates_app_from_base_template() {
        let data_dir = temp_data_dir();
        let base_app_dir = data_dir.join("base_app");
        std_fs::create_dir_all(data_dir.join(APPS_DIRECTORY)).expect("create apps dir");
        write_base_app(&base_app_dir);

        let service = AppService::new(
            &Config {
                data_dir: data_dir.clone(),
            },
            base_app_dir,
        );

        let app = tauri::async_runtime::block_on(service.create("My First App", " Does things "))
            .expect("create app");

        assert_eq!(app.id, "my-first-app");
        assert_eq!(app.name, "My First App");
        assert_eq!(app.description, "Does things");

        let app_dir = data_dir.join(APPS_DIRECTORY).join("my-first-app");
        assert!(app_dir.join(SOURCE_DIRECTORY).join("index.html").is_file());
        assert!(app_dir.join(SOURCE_DIRECTORY).join("bridge.js").is_file());

        let metadata: serde_json::Value = serde_json::from_str(
            &std_fs::read_to_string(app_dir.join(METADATA_FILE)).expect("read metadata"),
        )
        .expect("parse metadata");
        assert_eq!(metadata["name"].as_str(), Some("My First App"));
        assert_eq!(metadata["desc"].as_str(), Some("Does things"));

        let duplicate = tauri::async_runtime::block_on(service.create("My First App", ""))
            .expect("create duplicate app");
        assert_eq!(duplicate.id, "my-first-app-2");

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn deletes_app_and_its_files() {
        let data_dir = temp_data_dir();
        let base_app_dir = data_dir.join("base_app");
        std_fs::create_dir_all(data_dir.join(APPS_DIRECTORY)).expect("create apps dir");
        write_base_app(&base_app_dir);

        let service = AppService::new(
            &Config {
                data_dir: data_dir.clone(),
            },
            base_app_dir,
        );

        let app =
            tauri::async_runtime::block_on(service.create("Delete Me", "")).expect("create app");
        let app_dir = data_dir.join(APPS_DIRECTORY).join(&app.id);
        assert!(app_dir.is_dir());

        tauri::async_runtime::block_on(service.delete(&app.id)).expect("delete app");

        assert!(!app_dir.exists());
        assert!(
            tauri::async_runtime::block_on(service.list())
                .expect("list apps")
                .is_empty()
        );

        let error = tauri::async_runtime::block_on(service.delete(&app.id))
            .expect_err("deleting a missing app should fail");
        assert_eq!(error.kind(), io::ErrorKind::NotFound);

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn rejects_empty_names() {
        let data_dir = temp_data_dir();
        let base_app_dir = data_dir.join("base_app");
        std_fs::create_dir_all(data_dir.join(APPS_DIRECTORY)).expect("create apps dir");
        write_base_app(&base_app_dir);

        let service = AppService::new(
            &Config {
                data_dir: data_dir.clone(),
            },
            base_app_dir,
        );

        let error = tauri::async_runtime::block_on(service.create("   ", "description"))
            .expect_err("empty name should be rejected");

        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn derives_safe_app_ids() {
        assert_eq!(app_id_from_name("Hello, World!"), "hello-world");
        assert_eq!(
            app_id_from_name("  Spaces   everywhere  "),
            "spaces-everywhere"
        );
        assert_eq!(app_id_from_name("Café"), "caf");
        assert_eq!(app_id_from_name("..."), "app");

        let long = "a".repeat(MAX_APP_ID_LENGTH + 20);
        assert_eq!(app_id_from_name(&long).len(), MAX_APP_ID_LENGTH);

        for name in [
            "Hello, World!",
            "  Spaces   everywhere  ",
            "Café",
            "...",
            long.as_str(),
        ] {
            let id = app_id_from_name(name);
            assert!(
                is_valid_app_id(&id),
                "`{name}` produced invalid app id `{id}`"
            );
        }
    }
}
