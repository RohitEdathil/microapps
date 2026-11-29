//! Shared app state: data paths, MCP endpoint and UI controller.

use std::{
    env,
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
};

use tauri::{AppHandle, Manager, Runtime, path::BaseDirectory};

use super::{
    store::{APPS_DIRECTORY, SESSIONS_DIRECTORY},
    ui_controller::UiController,
};
use crate::services::{
    console::ConsoleStore,
    skills::{self, SkillStore},
};

/// Environment variable that overrides the data directory.
const DATA_DIR_ENV: &str = "MICROAPPS_DATA_DIR";

/// Base app template inside the bundled resources.
const BASE_APP_PATH: &str = "resources/base_app";

/// Shared state for every service function and the MCP server.
#[derive(Clone)]
pub struct Context {
    data_dir: PathBuf,
    apps_dir: PathBuf,
    sessions_dir: PathBuf,
    base_app_dir: PathBuf,
    mcp_endpoint: Arc<RwLock<Option<String>>>,
    console: ConsoleStore,
    skills: SkillStore,
    ui: UiController,
}

impl Context {
    /// Initializes the context from the running app.
    pub fn init<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Self> {
        let data_dir = match env::var_os(DATA_DIR_ENV) {
            Some(dir) => PathBuf::from(dir),
            None => app.path().app_data_dir()?,
        };
        let base_app_dir = app.path().resolve(BASE_APP_PATH, BaseDirectory::Resource)?;
        let skills_dir = app
            .path()
            .resolve(skills::SKILLS_RESOURCE_PATH, BaseDirectory::Resource)?;

        Ok(Self::new(
            data_dir,
            base_app_dir,
            SkillStore::from_dir(skills_dir),
            UiController::new(app.clone()),
        ))
    }

    /// Creates a context rooted at an explicit data directory.
    pub fn new(
        data_dir: impl Into<PathBuf>,
        base_app_dir: impl Into<PathBuf>,
        skills: SkillStore,
        ui: UiController,
    ) -> Self {
        let data_dir = data_dir.into();

        Self {
            apps_dir: data_dir.join(APPS_DIRECTORY),
            sessions_dir: data_dir.join(SESSIONS_DIRECTORY),
            base_app_dir: base_app_dir.into(),
            data_dir,
            mcp_endpoint: Arc::new(RwLock::new(None)),
            console: ConsoleStore::default(),
            skills,
            ui,
        }
    }

    /// Creates a test context with default skills and a no-op UI controller.
    #[cfg(test)]
    pub fn for_test(data_dir: impl Into<PathBuf>) -> Self {
        let data_dir = data_dir.into();
        let base_app_dir = data_dir.join("base_app");

        Self::new(
            data_dir,
            base_app_dir,
            SkillStore::default(),
            UiController::default(),
        )
    }

    /// Root directory of the data store.
    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    /// Directory that holds one directory per app.
    pub(crate) fn apps_dir(&self) -> &Path {
        &self.apps_dir
    }

    /// Directory that holds one draft directory per app.
    pub(crate) fn sessions_dir(&self) -> &Path {
        &self.sessions_dir
    }

    /// Template copied into a new app's directory.
    pub(crate) fn base_app_dir(&self) -> &Path {
        &self.base_app_dir
    }

    /// Controller that refreshes the host UI.
    pub fn ui(&self) -> &UiController {
        &self.ui
    }

    /// Console output captured from open edit sessions.
    pub fn console(&self) -> &ConsoleStore {
        &self.console
    }

    /// Agent skills loaded from the bundled resources.
    pub fn skills(&self) -> &SkillStore {
        &self.skills
    }

    /// Publishes or clears the URL of the running MCP endpoint.
    pub(crate) fn set_mcp_endpoint(&self, url: Option<String>) {
        *self
            .mcp_endpoint
            .write()
            .expect("MCP endpoint lock poisoned") = url;
    }

    /// MCP endpoint URL, or `None` when the server is not listening.
    pub fn mcp_endpoint(&self) -> Option<String> {
        self.mcp_endpoint
            .read()
            .expect("MCP endpoint lock poisoned")
            .clone()
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn context() -> Context {
        Context::for_test(PathBuf::from("data"))
    }

    #[test]
    fn publishes_the_mcp_endpoint_while_the_server_is_running() {
        let context = context();
        assert_eq!(context.mcp_endpoint(), None);

        context.set_mcp_endpoint(Some("http://127.0.0.1:8765/mcp".to_owned()));
        assert_eq!(
            context.mcp_endpoint().as_deref(),
            Some("http://127.0.0.1:8765/mcp")
        );

        context.set_mcp_endpoint(None);
        assert_eq!(context.mcp_endpoint(), None);
    }

    #[test]
    fn clones_observe_the_same_mcp_endpoint() {
        let context = context();
        let clone = context.clone();

        context.set_mcp_endpoint(Some("http://127.0.0.1:8765/mcp".to_owned()));

        assert_eq!(clone.mcp_endpoint(), context.mcp_endpoint());
    }
}
