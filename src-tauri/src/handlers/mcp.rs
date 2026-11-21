use rmcp::{
    Json, ServerHandler,
    handler::server::wrapper::Parameters,
    schemars::{self, JsonSchema},
    tool, tool_handler, tool_router,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime, State};

use crate::{
    core::ui_controller::UiController,
    services::apps::{App, AppService, AppSortColumn},
};

/// Arguments for [`MicroappsServer::list_apps`].
#[derive(Debug, Deserialize, JsonSchema)]
struct ListAppsParams {
    /// Text matched against app names and descriptions. Every
    /// whitespace-separated term must occur. Empty matches every app.
    #[serde(default)]
    query: String,
    /// Column to sort by: `name` or `last-viewed`.
    #[serde(default)]
    sort: AppSortColumn,
    /// Whether to sort descending.
    #[serde(default)]
    descending: bool,
}

/// Arguments for [`MicroappsServer::create_app`].
#[derive(Debug, Deserialize, JsonSchema)]
struct CreateAppParams {
    /// Name of the new app. Cannot be empty.
    name: String,
    /// Description of the new app. Defaults to an empty string.
    #[serde(default)]
    description: String,
}

/// Arguments for [`MicroappsServer::update_app`].
#[derive(Debug, Deserialize, JsonSchema)]
struct UpdateAppParams {
    /// Id of the app to update, for example `microapp:<uuid>`.
    app_id: String,
    /// New name. Cannot be empty.
    name: String,
    /// New description.
    description: String,
}

/// Arguments for [`MicroappsServer::delete_app`].
#[derive(Debug, Deserialize, JsonSchema)]
struct AppIdParams {
    /// Id of the app, for example `microapp:<uuid>`.
    app_id: String,
}

/// Result of [`MicroappsServer::delete_app`].
#[derive(Debug, Serialize, JsonSchema)]
struct DeletedApp {
    app_id: String,
    deleted: bool,
}

/// MCP server that resolves services from Tauri-managed state.
#[derive(Clone)]
pub struct MicroappsServer<R: Runtime> {
    app: AppHandle<R>,
}

impl<R: Runtime> MicroappsServer<R> {
    /// Creates an MCP server backed by the supplied Tauri app handle.
    pub fn new(app: AppHandle<R>) -> Self {
        Self { app }
    }

    /// Resolves the managed app service for a tool call.
    fn app_service(&self) -> Result<State<'_, AppService>, String> {
        self.app
            .try_state::<AppService>()
            .ok_or_else(|| "AppService is not managed".to_owned())
    }

    /// Resolves the managed UI controller for a tool call.
    fn ui_controller(&self) -> Result<State<'_, UiController>, String> {
        self.app
            .try_state::<UiController>()
            .ok_or_else(|| "UiController is not managed".to_owned())
    }
}

#[tool_router]
impl<R: Runtime> MicroappsServer<R> {
    /// Lists apps from the data store.
    #[tool(
        description = "List installed micro apps.",
        annotations(title = "List apps", read_only_hint = true)
    )]
    async fn list_apps(
        &self,
        Parameters(params): Parameters<ListAppsParams>,
    ) -> Result<Json<Vec<App>>, String> {
        self.app_service()?
            .list(&params.query, params.sort, params.descending)
            .await
            .map(Json)
            .map_err(|error| error.to_string())
    }

    /// Creates an app from the base app template.
    #[tool(
        description = "Create a new micro app.",
        annotations(title = "Create app")
    )]
    async fn create_app(
        &self,
        Parameters(params): Parameters<CreateAppParams>,
    ) -> Result<Json<App>, String> {
        let app = self
            .app_service()?
            .create(&params.name, &params.description)
            .await
            .map_err(|error| error.to_string())?;

        self.ui_controller()?.refresh_list_page();

        Ok(Json(app))
    }

    /// Updates an app's name and description.
    #[tool(
        description = "Update a micro app's name and description.",
        annotations(title = "Update app")
    )]
    async fn update_app(
        &self,
        Parameters(params): Parameters<UpdateAppParams>,
    ) -> Result<Json<App>, String> {
        let app = self
            .app_service()?
            .update(&params.app_id, &params.name, &params.description)
            .await
            .map_err(|error| error.to_string())?;

        let ui = self.ui_controller()?;
        ui.refresh_list_page();
        ui.refresh_app(&app.id);

        Ok(Json(app))
    }

    /// Deletes an app and every file in its directory.
    #[tool(
        description = "Permanently delete a micro app.",
        annotations(title = "Delete app", destructive_hint = true)
    )]
    async fn delete_app(
        &self,
        Parameters(params): Parameters<AppIdParams>,
    ) -> Result<Json<DeletedApp>, String> {
        let app_id = params.app_id;

        self.app_service()?
            .delete(&app_id)
            .await
            .map_err(|error| error.to_string())?;

        let ui = self.ui_controller()?;
        ui.refresh_list_page();
        ui.refresh_app(&app_id);

        Ok(Json(DeletedApp {
            app_id,
            deleted: true,
        }))
    }
}

#[tool_handler(
    name = "microapps",
    version = "0.1.0",
    instructions = "Manage self-contained micro apps stored by the microapps runtime."
)]
impl<R: Runtime> ServerHandler for MicroappsServer<R> {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exposes_the_app_lifecycle_tools() {
        let mut names = MicroappsServer::<tauri::Wry>::tool_router()
            .list_all()
            .into_iter()
            .map(|tool| tool.name.to_string())
            .collect::<Vec<_>>();
        names.sort();

        assert_eq!(
            names,
            ["create_app", "delete_app", "list_apps", "update_app",]
        );
    }
}
