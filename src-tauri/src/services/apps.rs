use std::{
    cmp::Ordering,
    io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use log::warn;
use rmcp::schemars;
use serde::{Deserialize, Serialize};
use tokio::fs;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};
use uuid::Uuid;

use crate::core::{config::Config, file_server, store::APPS_DIRECTORY};

/// File inside each app directory that describes the app.
const METADATA_FILE: &str = "metadata.json";

/// Directory inside an app that holds the generated source code.
const SOURCE_DIRECTORY: &str = "src";

/// Prefix on every generated app id, for example `microapp:<uuid>`.
const APP_ID_PREFIX: &str = "microapp:";

/// An installed micro app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct App {
    /// Directory name of the app, for example `microapp:<uuid>`.
    pub id: String,
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub banner_url: Option<String>,
    pub last_viewed_at: Option<u64>,
}

/// An app together with the URL its source is served from.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct LoadedApp {
    pub app: App,
    pub source_url: String,
}

/// Columns the app list can be sorted by.
#[derive(
    Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "kebab-case")]
pub enum AppSortColumn {
    #[default]
    Name,
    LastViewed,
}

/// Shape of an app's `metadata.json` file.
#[derive(Debug, Deserialize, Serialize)]
struct AppMetadata {
    name: String,
    #[serde(default, rename = "desc", alias = "description")]
    description: String,
    #[serde(default)]
    last_viewed_at: Option<u64>,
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

    /// Lists every app that has a metadata file, keeping the apps that match
    /// `query` and ordering them by `column`, descending when `descending` is
    /// true.
    pub async fn list(
        &self,
        query: &str,
        column: AppSortColumn,
        descending: bool,
    ) -> io::Result<Vec<App>> {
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

            let app = self.read_app(&path, &metadata_path).await?;
            apps.push(app);
        }

        apps.retain(|app| matches_search(query, &[&app.name, &app.description]));
        sort_apps(&mut apps, column, descending);

        Ok(apps)
    }

    /// Creates a new app by copying the base app and writing its metadata.
    ///
    /// The app id is a randomly generated UUID prefixed with `microapp:`.
    /// If copying fails, the partially created app directory is removed so it
    /// never shows up in the app list.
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

        let (id, app_dir) = self.reserve_app_dir().await?;

        if let Err(error) = self.populate_app(&app_dir, name, description).await {
            if let Err(cleanup_error) = fs::remove_dir_all(&app_dir).await {
                warn!(
                    "failed to clean up incomplete app `{}`: {cleanup_error}",
                    app_dir.display()
                );
            }

            return Err(error);
        }

        let banner_url = self.banner_url(&id).await;

        Ok(App {
            id,
            name: name.to_owned(),
            description: description.to_owned(),
            banner_url,
            last_viewed_at: None,
        })
    }

    /// Reserves a new app directory named after a prefixed, randomly generated
    /// UUID.
    ///
    /// The loop retries on the astronomically unlikely event of a collision
    /// with an existing app directory.
    async fn reserve_app_dir(&self) -> io::Result<(String, PathBuf)> {
        loop {
            let id = format!("{APP_ID_PREFIX}{}", Uuid::new_v4());
            let app_dir = self.apps_dir.join(&id);

            match fs::create_dir(&app_dir).await {
                Ok(()) => return Ok((id, app_dir)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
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

    /// Updates an app's name and description in its metadata file.
    pub async fn update(&self, id: &str, name: &str, description: &str) -> io::Result<App> {
        let name = name.trim();
        let description = description.trim();

        if name.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "app name cannot be empty",
            ));
        }

        let app_dir = self.app_dir(id)?;
        let metadata_path = app_dir.join(METADATA_FILE);

        if !is_file(&metadata_path).await {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("app `{id}` not found"),
            ));
        }

        let mut metadata = read_metadata(id, &metadata_path).await?;
        metadata.name = name.to_owned();
        metadata.description = description.to_owned();
        write_metadata(&metadata_path, &metadata).await?;

        Ok(App {
            id: id.to_owned(),
            name: name.to_owned(),
            description: description.to_owned(),
            banner_url: self.banner_url(id).await,
            last_viewed_at: metadata.last_viewed_at,
        })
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

    /// Loads an app and verifies its source. Records the view when
    /// `record_view` is true.
    pub async fn load(&self, id: &str, record_view: bool) -> io::Result<LoadedApp> {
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

        // Fail before recording a view when there is nothing to open.
        let source_url = self.get_app_url(id).await?;

        let mut metadata = read_metadata(id, &metadata_path).await?;

        if record_view {
            if let Ok(timestamp) = now_millis() {
                metadata.last_viewed_at = Some(timestamp);
            }

            if let Err(error) = write_metadata(&metadata_path, &metadata).await {
                warn!("failed to record view for app `{id}`: {error}");
            }
        }

        Ok(LoadedApp {
            app: App {
                id: id.to_owned(),
                name: metadata.name,
                description: metadata.description,
                banner_url: self.banner_url(id).await,
                last_viewed_at: metadata.last_viewed_at,
            },
            source_url,
        })
    }

    /// Absolute directory that contains an app's source files.
    pub fn source_dir(&self, id: &str) -> io::Result<PathBuf> {
        Ok(self.app_dir(id)?.join(SOURCE_DIRECTORY))
    }

    /// URL of the app's card banner: its own `banner.svg` when present,
    /// otherwise the runtime-provided default.
    async fn banner_url(&self, id: &str) -> Option<String> {
        let banner_path = self.source_dir(id).ok()?.join(file_server::BANNER_FILE);

        if is_file(&banner_path).await {
            Some(file_server::build_banner_url(id))
        } else {
            Some(file_server::build_default_banner_url())
        }
    }

    /// Resolves the URL of an app's source, verifying that it exists.
    pub async fn get_app_url(&self, id: &str) -> io::Result<String> {
        let index_path = self.source_dir(id)?.join(file_server::INDEX_FILE);

        if !is_file(&index_path).await {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!(
                    "app `{id}` has no source (expected `{}`)",
                    index_path.display()
                ),
            ));
        }

        Ok(file_server::build_source_url(id))
    }

    /// Reads an app's metadata and resolves its card banner.
    async fn read_app(&self, app_dir: &Path, metadata_path: &Path) -> io::Result<App> {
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

        let metadata = read_metadata(id, metadata_path).await?;

        Ok(App {
            id: id.to_owned(),
            name: metadata.name,
            description: metadata.description,
            banner_url: self.banner_url(id).await,
            last_viewed_at: metadata.last_viewed_at,
        })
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

/// App ids are directory names and URL path segments, formatted as
/// `microapp:` followed by a canonical lowercase, hyphenated UUID.
fn is_valid_app_id(id: &str) -> bool {
    let Some(uuid) = id.strip_prefix(APP_ID_PREFIX) else {
        return false;
    };

    Uuid::parse_str(uuid).is_ok_and(|parsed| parsed.hyphenated().to_string() == uuid)
}

/// Normalizes text for search by stripping diacritics, lowercasing and
/// collapsing every run of non-alphanumeric characters into one space.
///
/// For example, `"Café Menu"`, `"cafe-menu"` and `"CAFE  menu"` all normalize
/// to `"cafe menu"`.
fn normalize_search_text(text: &str) -> String {
    fold_text(text)
        .chars()
        .map(|character| {
            if character.is_alphanumeric() {
                character
            } else {
                ' '
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Whether every whitespace-separated term in `query` occurs in `fields`.
///
/// Matching is substring-based on normalized text, so a query of `"cafe"` finds
/// `"Café"` and `"the-cafe"`. An empty query matches every app.
fn matches_search(query: &str, fields: &[&str]) -> bool {
    let query = normalize_search_text(query);

    if query.is_empty() {
        return true;
    }

    let haystack = normalize_search_text(&fields.join(" "));

    query.split(' ').all(|term| haystack.contains(term))
}

/// Orders `apps` in place by `column`, descending when `descending` is true.
fn sort_apps(apps: &mut [App], column: AppSortColumn, descending: bool) {
    apps.sort_by(|a, b| match column {
        AppSortColumn::Name => {
            let ordering = compare_names(a, b);

            if descending {
                ordering.reverse()
            } else {
                ordering
            }
        }
        AppSortColumn::LastViewed => {
            compare_last_viewed(a, b, descending).then_with(|| compare_names(a, b))
        }
    });
}

/// Case- and accent-insensitive comparison of app names.
fn compare_names(a: &App, b: &App) -> Ordering {
    fold_text(&a.name).cmp(&fold_text(&b.name))
}

/// Compares view timestamps with apps that were never viewed last, regardless
/// of direction.
fn compare_last_viewed(a: &App, b: &App, descending: bool) -> Ordering {
    match (a.last_viewed_at, b.last_viewed_at) {
        (Some(a_time), Some(b_time)) => {
            if descending {
                b_time.cmp(&a_time)
            } else {
                a_time.cmp(&b_time)
            }
        }
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

/// Strips diacritics and lowercases text, leaving every other character as is.
fn fold_text(text: &str) -> String {
    text.nfkd()
        .filter(|character| !is_combining_mark(*character))
        .flat_map(char::to_lowercase)
        .collect()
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

/// Current wall-clock time as Unix milliseconds.
fn now_millis() -> io::Result<u64> {
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?;

    u64::try_from(elapsed.as_millis()).map_err(|_| io::Error::other("system clock is out of range"))
}

/// Reads and parses an app's `metadata.json`.
async fn read_metadata(id: &str, metadata_path: &Path) -> io::Result<AppMetadata> {
    let contents = fs::read_to_string(metadata_path).await.map_err(|error| {
        warn!(
            "failed to read metadata for app `{id}` from `{}`: {error}",
            metadata_path.display()
        );
        error
    })?;

    serde_json::from_str(&contents).map_err(|error| {
        warn!(
            "invalid metadata for app `{id}` in `{}`: {error}",
            metadata_path.display()
        );
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("invalid metadata for app `{id}`: {error}"),
        )
    })
}

/// Serializes app metadata to `metadata_path`, preserving every field.
async fn write_metadata(metadata_path: &Path, metadata: &AppMetadata) -> io::Result<()> {
    let contents = serde_json::to_string_pretty(metadata)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;

    fs::write(metadata_path, contents).await
}

#[cfg(test)]
mod tests {
    use std::{fs as std_fs, path::PathBuf};

    use super::*;

    fn temp_data_dir() -> PathBuf {
        std::env::temp_dir().join(format!(
            "microapps-apps-test-{}-{}",
            std::process::id(),
            Uuid::new_v4()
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
    }

    fn assert_prefixed_uuid(id: &str) {
        let uuid = id
            .strip_prefix(APP_ID_PREFIX)
            .unwrap_or_else(|| panic!("app id `{id}` is missing the `{APP_ID_PREFIX}` prefix"));

        assert!(
            Uuid::parse_str(uuid).is_ok(),
            "app id `{id}` does not contain a UUID"
        );
        assert!(is_valid_app_id(id), "app id `{id}` is not valid");
    }

    fn set_last_viewed(data_dir: &Path, app_id: &str, last_viewed_at: u64) {
        let metadata_path = data_dir
            .join(APPS_DIRECTORY)
            .join(app_id)
            .join(METADATA_FILE);
        let mut metadata: serde_json::Value =
            serde_json::from_str(&std_fs::read_to_string(&metadata_path).expect("read metadata"))
                .expect("parse metadata");
        metadata["last_viewed_at"] = serde_json::json!(last_viewed_at);
        std_fs::write(
            &metadata_path,
            serde_json::to_string_pretty(&metadata).expect("serialize metadata"),
        )
        .expect("write metadata");
    }

    #[test]
    fn validates_app_ids() {
        let generated = format!("{APP_ID_PREFIX}{}", Uuid::new_v4());
        assert!(is_valid_app_id(&generated));
        assert!(is_valid_app_id(
            "microapp:00000000-0000-0000-0000-000000000000"
        ));

        for invalid in [
            "",
            "..",
            "bad/id",
            "my-first-app",
            "microapp:",
            "microapp:not-a-uuid",
            "microapp:../escape",
            "microapp:00000000-0000-0000-0000-00000000000A",
            "microapp:00000000000000000000000000000001",
            "MicroApp:00000000-0000-0000-0000-000000000000",
        ] {
            assert!(!is_valid_app_id(invalid), "`{invalid}` should be invalid");
        }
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

        assert_prefixed_uuid(&app.id);
        assert_eq!(app.name, "My First App");
        assert_eq!(app.description, "Does things");
        assert_eq!(app.last_viewed_at, None);

        let app_dir = data_dir.join(APPS_DIRECTORY).join(&app.id);
        assert!(app_dir.join(SOURCE_DIRECTORY).join("index.html").is_file());
        assert_eq!(
            app.banner_url,
            Some(file_server::build_default_banner_url())
        );

        let metadata: serde_json::Value = serde_json::from_str(
            &std_fs::read_to_string(app_dir.join(METADATA_FILE)).expect("read metadata"),
        )
        .expect("parse metadata");
        assert_eq!(metadata["name"].as_str(), Some("My First App"));
        assert_eq!(metadata["desc"].as_str(), Some("Does things"));

        let duplicate = tauri::async_runtime::block_on(service.create("My First App", ""))
            .expect("create duplicate app");
        assert_ne!(duplicate.id, app.id);
        assert_prefixed_uuid(&duplicate.id);

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn falls_back_to_the_default_banner() {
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
            tauri::async_runtime::block_on(service.create("No Banner", "")).expect("create app");
        assert_eq!(
            app.banner_url,
            Some(file_server::build_default_banner_url())
        );

        let banner_path = data_dir
            .join(APPS_DIRECTORY)
            .join(&app.id)
            .join(SOURCE_DIRECTORY)
            .join(file_server::BANNER_FILE);
        std_fs::write(&banner_path, "<svg></svg>").expect("write banner");

        let listed = tauri::async_runtime::block_on(service.list("", AppSortColumn::Name, false))
            .expect("list apps");
        assert_eq!(listed.len(), 1);
        assert_eq!(
            listed[0].banner_url,
            Some(file_server::build_banner_url(&app.id))
        );

        std_fs::remove_file(&banner_path).expect("remove banner");

        let listed = tauri::async_runtime::block_on(service.list("", AppSortColumn::Name, false))
            .expect("list apps");
        assert_eq!(listed.len(), 1);
        assert_eq!(
            listed[0].banner_url,
            Some(file_server::build_default_banner_url())
        );

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn filters_and_sorts_apps() {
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

        let cafe = tauri::async_runtime::block_on(service.create("Café Menu", "Coffee and cake"))
            .expect("create app");
        tauri::async_runtime::block_on(service.create("Beta", "Second app")).expect("create app");
        let eclair =
            tauri::async_runtime::block_on(service.create("Éclair", "")).expect("create app");

        // Give the apps explicit view times; `Beta` was never viewed.
        set_last_viewed(&data_dir, &cafe.id, 200);
        set_last_viewed(&data_dir, &eclair.id, 100);

        let list = |query: &str, column: AppSortColumn, descending: bool| {
            tauri::async_runtime::block_on(service.list(query, column, descending))
                .expect("list apps")
                .into_iter()
                .map(|app| app.name)
                .collect::<Vec<_>>()
        };

        assert_eq!(
            list("", AppSortColumn::Name, false),
            ["Beta", "Café Menu", "Éclair"]
        );
        assert_eq!(
            list("", AppSortColumn::Name, true),
            ["Éclair", "Café Menu", "Beta"]
        );

        // Normalized matching ignores case, diacritics and punctuation, and
        // requires every term to occur in the name or description.
        assert_eq!(list("cafe", AppSortColumn::Name, false), ["Café Menu"]);
        assert_eq!(
            list("CAKE  coffee", AppSortColumn::Name, false),
            ["Café Menu"]
        );
        assert_eq!(
            list("menu-coffee", AppSortColumn::Name, false),
            ["Café Menu"]
        );
        assert_eq!(list("second", AppSortColumn::Name, false), ["Beta"]);
        assert!(list("nothing", AppSortColumn::Name, false).is_empty());

        // Never-viewed apps sort last in both directions.
        assert_eq!(
            list("", AppSortColumn::LastViewed, true),
            ["Café Menu", "Éclair", "Beta"]
        );
        assert_eq!(
            list("", AppSortColumn::LastViewed, false),
            ["Éclair", "Café Menu", "Beta"]
        );

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn updates_app_metadata() {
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

        let app = tauri::async_runtime::block_on(service.create("Old Name", "Old description"))
            .expect("create app");

        let updated = tauri::async_runtime::block_on(service.update(
            &app.id,
            " New Name ",
            " New description ",
        ))
        .expect("update app");

        assert_eq!(updated.id, app.id);
        assert_eq!(updated.name, "New Name");
        assert_eq!(updated.description, "New description");

        let loaded = tauri::async_runtime::block_on(service.load(&app.id, true)).expect("load app");
        assert_eq!(loaded.app.id, updated.id);
        assert_eq!(loaded.app.name, updated.name);
        assert_eq!(loaded.app.description, updated.description);
        assert!(loaded.app.last_viewed_at.is_some());
        assert_eq!(loaded.source_url, file_server::build_source_url(&app.id));

        let app_dir = data_dir.join(APPS_DIRECTORY).join(&app.id);
        let metadata: serde_json::Value = serde_json::from_str(
            &std_fs::read_to_string(app_dir.join(METADATA_FILE)).expect("read metadata"),
        )
        .expect("parse metadata");
        assert_eq!(metadata["name"].as_str(), Some("New Name"));
        assert_eq!(metadata["desc"].as_str(), Some("New description"));

        let error = tauri::async_runtime::block_on(service.update(&app.id, "   ", "description"))
            .expect_err("empty name should be rejected");
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);

        let missing = format!("{APP_ID_PREFIX}{}", Uuid::new_v4());
        let error = tauri::async_runtime::block_on(service.update(&missing, "Name", "Description"))
            .expect_err("updating a missing app should fail");
        assert_eq!(error.kind(), io::ErrorKind::NotFound);

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn records_and_preserves_last_viewed_at() {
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

        let app = tauri::async_runtime::block_on(service.create("Viewed App", "Description"))
            .expect("create app");
        assert_eq!(app.last_viewed_at, None);

        let loaded = tauri::async_runtime::block_on(service.load(&app.id, true)).expect("load app");
        let timestamp = loaded.app.last_viewed_at.expect("view timestamp is set");
        assert!(timestamp > 0, "view timestamp should be recorded");
        assert_eq!(loaded.app.id, app.id);
        assert_eq!(loaded.app.name, "Viewed App");
        assert_eq!(loaded.app.description, "Description");
        assert_eq!(
            loaded.source_url,
            file_server::build_source_url(&loaded.app.id)
        );

        let listed = tauri::async_runtime::block_on(service.list("", AppSortColumn::Name, false))
            .expect("list apps");
        assert_eq!(listed, vec![loaded.app.clone()]);

        let metadata: serde_json::Value = serde_json::from_str(
            &std_fs::read_to_string(
                data_dir
                    .join(APPS_DIRECTORY)
                    .join(&app.id)
                    .join(METADATA_FILE),
            )
            .expect("read metadata"),
        )
        .expect("parse metadata");
        assert_eq!(metadata["last_viewed_at"].as_u64(), Some(timestamp));
        assert_eq!(metadata["desc"].as_str(), Some("Description"));

        let renamed =
            tauri::async_runtime::block_on(service.update(&app.id, "Renamed", "New description"))
                .expect("update app");
        assert_eq!(renamed.last_viewed_at, Some(timestamp));

        let missing = format!("{APP_ID_PREFIX}{}", Uuid::new_v4());
        let error = tauri::async_runtime::block_on(service.load(&missing, true))
            .expect_err("loading a missing app should fail");
        assert_eq!(error.kind(), io::ErrorKind::NotFound);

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
            tauri::async_runtime::block_on(service.list("", AppSortColumn::Name, false))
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
}
