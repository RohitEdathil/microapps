use std::collections::BTreeMap;

use rmcp::{
    Json,
    handler::server::wrapper::Parameters,
    schemars::{self, JsonSchema},
    tool, tool_router,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime};

use crate::{
    core::{context::Context, windows},
    services::{
        apps::{self, App, AppSortColumn},
        console::{self, ConsolePage},
        database::{self, QueryInput, QueryResult},
        editor::{self, DirEntry, GrepResult, Session},
        network::{self as network_service, NetworkResponse},
        settings::{self, AppSettings},
        skills::{LoadedSkill, SkillSummary},
    },
};

fn default_true() -> bool {
    true
}

/// Arguments for [`MicroappsServer::list_apps`].
#[derive(Debug, Deserialize, JsonSchema)]
struct ListAppsParams {
    /// Terms matched against app names and descriptions; empty matches all.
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

/// Result of [`MicroappsServer::list_apps`].
#[derive(Debug, Serialize, JsonSchema)]
struct AppList {
    apps: Vec<App>,
}

/// Result of [`MicroappsServer::delete_app`].
#[derive(Debug, Serialize, JsonSchema)]
struct DeletedApp {
    app_id: String,
    deleted: bool,
}

/// Arguments for [`MicroappsServer::run_queries`].
#[derive(Debug, Deserialize, JsonSchema)]
struct RunQueriesParams {
    /// Id of the app, for example `microapp:<uuid>`.
    app_id: String,
    /// SQL statements to run in order. Each is a SQL string or `{ sql, params }`.
    queries: Vec<QueryInput>,
    /// Run the batch in one transaction. Defaults to true. Set false only for
    /// statements that cannot run in a transaction, such as `VACUUM`.
    #[serde(default = "default_true")]
    transaction: bool,
    /// Target the app's live database instead of the open edit session's
    /// database. Requires the user to grant agent access to live data in the
    /// app's settings.
    #[serde(default)]
    live: bool,
}

/// Arguments for [`MicroappsServer::http_request`].
#[derive(Debug, Deserialize, JsonSchema)]
struct HttpRequestParams {
    /// Id of the app, for example `microapp:<uuid>`.
    app_id: String,
    /// Absolute `http` or `https` URL to request.
    url: String,
    /// Request method such as `GET` or `POST`. Defaults to `GET`.
    #[serde(default)]
    method: Option<String>,
    /// Request headers as name/value pairs. Values may use `{{secret:name}}`
    /// placeholders for user-configured secrets.
    #[serde(default)]
    headers: BTreeMap<String, String>,
    /// Request body as text. Defaults to no body.
    #[serde(default)]
    body: Option<String>,
}

/// Arguments for [`MicroappsServer::delete_database`].
#[derive(Debug, Deserialize, JsonSchema)]
struct DeleteDatabaseParams {
    /// Id of the app, for example `microapp:<uuid>`.
    app_id: String,
}

/// Result of [`MicroappsServer::delete_database`].
#[derive(Debug, Serialize, JsonSchema)]
struct DeletedDatabase {
    app_id: String,
    deleted: bool,
}

/// Arguments for [`MicroappsServer::open_settings`].
#[derive(Debug, Deserialize, JsonSchema)]
struct OpenSettingsParams {
    /// Id of the app, for example `microapp:<uuid>`.
    app_id: String,
    /// Settings section to show. Defaults to the page's default section.
    #[serde(default)]
    section: Option<String>,
    /// Item to highlight within the section.
    #[serde(default)]
    item: Option<String>,
}

/// Arguments for [`MicroappsServer::start_session`].
#[derive(Debug, Deserialize, JsonSchema)]
struct StartSessionParams {
    /// Id of the app to edit, for example `microapp:<uuid>`.
    app_id: String,
}

/// Arguments for [`MicroappsServer::read_file`].
#[derive(Debug, Deserialize, JsonSchema)]
struct ReadFileParams {
    /// Id of the app being edited, for example `microapp:<uuid>`.
    app_id: String,
    /// Path within the app, for example `styles.css` or `assets/logo.svg`.
    path: String,
    /// Zero-based line to start reading from. Defaults to the first line.
    #[serde(default)]
    offset: usize,
    /// Maximum number of lines to return. Omit to read to the end of the file.
    #[serde(default)]
    limit: Option<usize>,
}

/// Arguments for [`MicroappsServer::edit_file`].
#[derive(Debug, Deserialize, JsonSchema)]
struct EditFileParams {
    /// Id of the app being edited, for example `microapp:<uuid>`.
    app_id: String,
    /// Path within the app, for example `styles.css` or `assets/logo.svg`.
    path: String,
    /// Exact text to replace.
    old_string: String,
    /// Replacement text.
    new_string: String,
    /// Replace every occurrence instead of requiring a single match.
    #[serde(default)]
    replace_all: bool,
}

/// Arguments for [`MicroappsServer::write_file`].
#[derive(Debug, Deserialize, JsonSchema)]
struct WriteFileParams {
    /// Id of the app being edited, for example `microapp:<uuid>`.
    app_id: String,
    /// Path within the app, for example `styles.css` or `assets/logo.svg`.
    path: String,
    /// Full file contents. The file is replaced, not appended to.
    contents: String,
}

/// Arguments for [`MicroappsServer::create_dir`].
#[derive(Debug, Deserialize, JsonSchema)]
struct CreateDirParams {
    /// Id of the app being edited, for example `microapp:<uuid>`.
    app_id: String,
    /// Directory within the app; missing parents are created.
    path: String,
}

/// Arguments for [`MicroappsServer::list_dir`].
#[derive(Debug, Deserialize, JsonSchema)]
struct ListDirParams {
    /// Id of the app being edited, for example `microapp:<uuid>`.
    app_id: String,
    /// Directory within the app. Defaults to the app root.
    #[serde(default)]
    path: String,
}

/// Arguments for [`MicroappsServer::grep`].
#[derive(Debug, Deserialize, JsonSchema)]
struct GrepParams {
    /// Id of the app being edited, for example `microapp:<uuid>`.
    app_id: String,
    /// Files or directories to search; empty searches the whole app.
    #[serde(default)]
    paths: Vec<String>,
    /// Regular expression matched against each line.
    pattern: String,
}

/// Arguments for [`MicroappsServer::read_console`].
#[derive(Debug, Deserialize, JsonSchema)]
struct ReadConsoleParams {
    /// Id of the app being edited, for example `microapp:<uuid>`.
    app_id: String,
    /// Only return events newer than this Unix millisecond timestamp. Defaults
    /// to 0.
    #[serde(default)]
    after: u64,
    /// Maximum events to return. Defaults to 100 and is capped at 2000.
    #[serde(default)]
    limit: Option<usize>,
}

/// Arguments for [`MicroappsServer::load_skill`].
#[derive(Debug, Deserialize, JsonSchema)]
struct LoadSkillParams {
    /// Skill name or `SKILL.md` URI, as returned by `list_skills`.
    skill: String,
}

/// Result of [`MicroappsServer::read_file`].
#[derive(Debug, Serialize, JsonSchema)]
struct FileContents {
    path: String,
    contents: String,
}

/// Result of [`MicroappsServer::write_file`].
#[derive(Debug, Serialize, JsonSchema)]
struct WrittenFile {
    path: String,
    bytes: usize,
}

/// Result of [`MicroappsServer::edit_file`].
#[derive(Debug, Serialize, JsonSchema)]
struct EditedFile {
    path: String,
    bytes: usize,
}

/// Result of [`MicroappsServer::create_dir`].
#[derive(Debug, Serialize, JsonSchema)]
struct CreatedDir {
    path: String,
}

/// Result of [`MicroappsServer::end_session`].
#[derive(Debug, Serialize, JsonSchema)]
struct EndedSession {
    app_id: String,
    ended: bool,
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

    /// Copies the managed context for a tool call.
    pub(crate) fn context(&self) -> Result<Context, String> {
        self.app
            .try_state::<Context>()
            .map(|context| context.inner().clone())
            .ok_or_else(|| "Context is not managed".to_owned())
    }
}

#[tool_router(vis = "pub(crate)")]
impl<R: Runtime> MicroappsServer<R> {
    /// Lists the agent skills served by the runtime.
    #[tool(
        description = "List agent skills served by the runtime. Native MCP \
                       clients can also use `skills/list`. Load a skill with \
                       `load_skill` before building or editing an app.",
        annotations(title = "List skills", read_only_hint = true)
    )]
    async fn list_skills(&self) -> Result<Json<Vec<SkillSummary>>, String> {
        let context = self.context()?;

        context.skills().list().map(Json)
    }

    /// Loads a skill's instructions.
    #[tool(
        description = "Load an agent skill's `SKILL.md` by name or URI. Native \
                       MCP clients can also read it through `resources/read`.",
        annotations(title = "Load skill", read_only_hint = true)
    )]
    async fn load_skill(
        &self,
        Parameters(params): Parameters<LoadSkillParams>,
    ) -> Result<Json<LoadedSkill>, String> {
        let context = self.context()?;

        context.skills().load(&params.skill).map(Json)
    }

    /// Lists apps from the data store.
    #[tool(
        description = "List installed micro apps.",
        annotations(title = "List apps", read_only_hint = true)
    )]
    async fn list_apps(
        &self,
        Parameters(params): Parameters<ListAppsParams>,
    ) -> Result<Json<AppList>, String> {
        let apps = apps::list(
            &self.context()?,
            &params.query,
            params.sort,
            params.descending,
        )
        .await
        .map_err(|error| error.to_string())?;

        Ok(Json(AppList { apps }))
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
        let app = apps::create(&self.context()?, &params.name, &params.description)
            .await
            .map_err(|error| error.to_string())?;

        self.context()?.ui().refresh_list_page();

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
        let app = apps::update(
            &self.context()?,
            &params.app_id,
            &params.name,
            &params.description,
        )
        .await
        .map_err(|error| error.to_string())?;

        let context = self.context()?;
        context.ui().refresh_list_page();
        context.ui().refresh_app(&app.id);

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

        apps::delete(&self.context()?, &app_id)
            .await
            .map_err(|error| error.to_string())?;

        let context = self.context()?;
        context.ui().refresh_list_page();
        context.ui().refresh_app(&app_id);

        Ok(Json(DeletedApp {
            app_id,
            deleted: true,
        }))
    }

    /// Runs SQL statements in order.
    #[tool(
        description = "Run multiple SQL statements in order.",
        annotations(title = "Run database queries")
    )]
    async fn run_queries(
        &self,
        Parameters(params): Parameters<RunQueriesParams>,
    ) -> Result<Json<Vec<QueryResult>>, String> {
        database::run_queries(
            &self.context()?,
            &params.app_id,
            !params.live,
            true,
            params.queries,
            params.transaction,
        )
        .await
        .map(Json)
        .map_err(|error| error.to_string())
    }

    /// Sends an outbound HTTP request for an app.
    #[tool(
        description = "Send an HTTP request from an app to one of its allowed \
                       domains. See the `app-network` skill for details.",
        annotations(title = "HTTP request")
    )]
    async fn http_request(
        &self,
        Parameters(params): Parameters<HttpRequestParams>,
    ) -> Result<Json<NetworkResponse>, String> {
        network_service::request(
            &self.context()?,
            &params.app_id,
            params.method.as_deref().unwrap_or("GET"),
            &params.url,
            &params.headers,
            params.body.as_deref(),
        )
        .await
        .map(Json)
        .map_err(|error| error.to_string())
    }

    /// Deletes the open edit session's database.
    #[tool(
        description = "Permanently delete the open edit session's database.",
        annotations(title = "Delete database", destructive_hint = true)
    )]
    async fn delete_database(
        &self,
        Parameters(params): Parameters<DeleteDatabaseParams>,
    ) -> Result<Json<DeletedDatabase>, String> {
        let app_id = params.app_id;
        let context = self.context()?;
        let deleted = database::delete(&context, &app_id, true)
            .await
            .map_err(|error| error.to_string())?;

        context.ui().refresh_session(&app_id);

        Ok(Json(DeletedDatabase { app_id, deleted }))
    }

    /// Reads an app's settings.
    #[tool(
        description = "Read an app's settings.",
        annotations(title = "Get app settings", read_only_hint = true)
    )]
    async fn get_settings(
        &self,
        Parameters(params): Parameters<AppIdParams>,
    ) -> Result<Json<AppSettings>, String> {
        settings::get(&self.context()?, &params.app_id, false)
            .await
            .map(Json)
            .map_err(|error| error.to_string())
    }

    /// Opens an app's settings window at a section and item.
    #[tool(
        description = "Open an app's settings window. Pass a `section` and an \
                       `item` to open that view with the item highlighted. \
                       When omitted, the window opens on its default section.",
        annotations(title = "Open settings", read_only_hint = true)
    )]
    async fn open_settings(
        &self,
        Parameters(params): Parameters<OpenSettingsParams>,
    ) -> Result<(), String> {
        let OpenSettingsParams {
            app_id,
            section,
            item,
        } = params;
        let context = self.context()?;
        let loaded = apps::load(&context, &app_id, false)
            .await
            .map_err(|error| error.to_string())?;
        windows::open_settings(&self.app, &loaded.app, section.as_deref(), item.as_deref())
            .map_err(|error| error.to_string())
    }

    /// Begins editing an app.
    #[tool(
        description = "Begin editing an app. Changes are held until \
                       `save_session`, so the running app is unaffected while \
                       you work. Starting again replaces any unsaved changes.",
        annotations(title = "Start editing")
    )]
    async fn start_session(
        &self,
        Parameters(params): Parameters<StartSessionParams>,
    ) -> Result<Json<Session>, String> {
        let context = self.context()?;

        let session = editor::start_session(&context, &params.app_id)
            .await
            .map_err(|error| error.to_string())?;

        let loaded = apps::load(&context, &session.app_id, false)
            .await
            .map_err(|error| error.to_string())?;

        windows::open_session(&self.app, &loaded.app).map_err(|error| error.to_string())?;

        Ok(Json(session))
    }

    /// Reads a text file from the app being edited.
    #[tool(
        description = "Read a UTF-8 text file from the app being edited. Paths \
                       are relative to the app root, where `index.html` is the \
                       entry point. Use `offset` and `limit` (line-based) to \
                       page through a large file.",
        annotations(title = "Read file", read_only_hint = true)
    )]
    async fn read_file(
        &self,
        Parameters(params): Parameters<ReadFileParams>,
    ) -> Result<Json<FileContents>, String> {
        let contents = editor::read_file(
            &self.context()?,
            &params.app_id,
            &params.path,
            params.offset,
            params.limit,
        )
        .await
        .map_err(|error| error.to_string())?;

        Ok(Json(FileContents {
            path: params.path,
            contents,
        }))
    }

    /// Searches app files for a regular expression.
    #[tool(
        description = "Search the app being edited for a regular expression, \
                       returning matching lines with path, line and column. \
                       `paths` may name files or directories (searched \
                       recursively); an empty list searches the whole app. \
                       Lowercase patterns match case-insensitively. Results are \
                       capped at 200 matches.",
        annotations(title = "Search files", read_only_hint = true)
    )]
    async fn grep(
        &self,
        Parameters(params): Parameters<GrepParams>,
    ) -> Result<Json<GrepResult>, String> {
        editor::grep(
            &self.context()?,
            &params.app_id,
            &params.paths,
            &params.pattern,
        )
        .await
        .map(Json)
        .map_err(|error| error.to_string())
    }

    /// Reads console output from the app being edited.
    #[tool(
        description = "Read console output and uncaught errors from the app \
                       running in its edit session. Returns up to `limit` \
                       events newer than the `after` Unix millisecond \
                       timestamp, plus the oldest and newest timestamps \
                       currently buffered. The buffer keeps the latest 2000 \
                       events per session. An `App reloaded` info event marks \
                       when the draft window loaded the platform bridge; an \
                       empty buffer means it did not load.",
        annotations(title = "Read console", read_only_hint = true)
    )]
    async fn read_console(
        &self,
        Parameters(params): Parameters<ReadConsoleParams>,
    ) -> Result<Json<ConsolePage>, String> {
        console::read(&self.context()?, &params.app_id, params.after, params.limit)
            .await
            .map(Json)
            .map_err(|error| error.to_string())
    }

    /// Replaces a string in a file being edited.
    #[tool(
        description = "Replace an exact string in a UTF-8 text file of the app \
                       being edited. `old_string` must occur exactly once unless \
                       `replace_all` is set. Prefer this over rewriting the whole \
                       file with `write_file`.",
        annotations(title = "Edit file")
    )]
    async fn edit_file(
        &self,
        Parameters(params): Parameters<EditFileParams>,
    ) -> Result<Json<EditedFile>, String> {
        let bytes = editor::edit_file(
            &self.context()?,
            &params.app_id,
            &params.path,
            &params.old_string,
            &params.new_string,
            params.replace_all,
        )
        .await
        .map_err(|error| error.to_string())?;

        self.context()?.ui().refresh_session(&params.app_id);

        Ok(Json(EditedFile {
            path: params.path,
            bytes,
        }))
    }

    /// Writes a text file to the app being edited.
    #[tool(
        description = "Write a UTF-8 text file to the app being edited, \
                       replacing the whole file. Paths are relative to the app \
                       root and missing parent directories are created.",
        annotations(title = "Write file")
    )]
    async fn write_file(
        &self,
        Parameters(params): Parameters<WriteFileParams>,
    ) -> Result<Json<WrittenFile>, String> {
        editor::write_file(
            &self.context()?,
            &params.app_id,
            &params.path,
            &params.contents,
        )
        .await
        .map_err(|error| error.to_string())?;

        self.context()?.ui().refresh_session(&params.app_id);

        Ok(Json(WrittenFile {
            path: params.path,
            bytes: params.contents.len(),
        }))
    }

    /// Creates a directory in the app being edited.
    #[tool(
        description = "Create a directory in the app being edited. Paths are \
                       relative to the app root and missing parents are \
                       created.",
        annotations(title = "Create directory")
    )]
    async fn create_dir(
        &self,
        Parameters(params): Parameters<CreateDirParams>,
    ) -> Result<Json<CreatedDir>, String> {
        editor::create_dir(&self.context()?, &params.app_id, &params.path)
            .await
            .map_err(|error| error.to_string())?;

        Ok(Json(CreatedDir { path: params.path }))
    }

    /// Lists one directory of the app being edited.
    #[tool(
        description = "List one directory of the app being edited, without \
                       recursing. Paths are relative to the app root; omit the \
                       path to list the app root.",
        annotations(title = "List directory", read_only_hint = true)
    )]
    async fn list_dir(
        &self,
        Parameters(params): Parameters<ListDirParams>,
    ) -> Result<Json<Vec<DirEntry>>, String> {
        editor::list_dir(&self.context()?, &params.app_id, &params.path)
            .await
            .map(Json)
            .map_err(|error| error.to_string())
    }

    /// Publishes the changes made while editing.
    #[tool(
        description = "Publish your changes so the running app uses them. The \
                       session stays open and its `source_url` keeps serving the \
                       published content, so editing can continue after saving.",
        annotations(title = "Save changes")
    )]
    async fn save_session(
        &self,
        Parameters(params): Parameters<AppIdParams>,
    ) -> Result<Json<Session>, String> {
        let context = self.context()?;

        let session = editor::save(&context, &params.app_id)
            .await
            .map_err(|error| error.to_string())?;

        context.ui().refresh_list_page();
        context.ui().refresh_app(&session.app_id);
        context.ui().session_saved(&session.app_id);

        Ok(Json(session))
    }

    /// Stops editing an app.
    #[tool(
        description = "Stop editing and discard any changes that were not \
                       saved.",
        annotations(title = "Stop editing", destructive_hint = true)
    )]
    async fn end_session(
        &self,
        Parameters(params): Parameters<AppIdParams>,
    ) -> Result<Json<EndedSession>, String> {
        let app_id = params.app_id;

        editor::end_session(&self.context()?, &app_id)
            .await
            .map_err(|error| error.to_string())?;

        windows::close_session(&self.app, &app_id);

        Ok(Json(EndedSession {
            app_id,
            ended: true,
        }))
    }
}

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
            [
                "create_app",
                "create_dir",
                "delete_app",
                "delete_database",
                "edit_file",
                "end_session",
                "get_settings",
                "grep",
                "http_request",
                "list_apps",
                "list_dir",
                "list_skills",
                "load_skill",
                "open_settings",
                "read_console",
                "read_file",
                "run_queries",
                "save_session",
                "start_session",
                "update_app",
                "write_file",
            ]
        );
    }
}
