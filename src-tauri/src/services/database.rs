//! Optional per-app SQLite databases.

use std::{
    collections::HashMap,
    io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use rmcp::schemars;
use rusqlite::{Connection, params, params_from_iter, types::Value as SqlValue};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::fs;

use crate::{
    core::{context::Context, fs::is_dir},
    services::{
        apps::{SOURCE_DIRECTORY, ensure_app_exists, ensure_valid_app_id},
        settings,
    },
};

/// File inside an app or session directory that holds its database.
pub const DATABASE_FILE: &str = "database.sqlite";

/// Table that records migrations already applied to a database.
const MIGRATIONS_TABLE: &str = "_microapps_migrations";

/// Database-related app settings.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct DatabaseSettings {
    /// Whether the agent may read and modify the app's live database.
    #[serde(default)]
    pub agent_live_data_access_allowed: bool,
}

/// One query accepted by [`run_queries`].
#[derive(Debug, Clone, Deserialize, schemars::JsonSchema)]
#[serde(untagged)]
pub enum QueryInput {
    /// A SQL statement without parameters.
    Sql(String),
    /// A SQL statement with positional parameters.
    Statement {
        sql: String,
        #[serde(default)]
        params: Vec<Value>,
    },
}

impl QueryInput {
    fn parts(&self) -> (&str, &[Value]) {
        match self {
            Self::Sql(sql) => (sql, &[]),
            Self::Statement { sql, params } => (sql, params),
        }
    }
}

/// Result of one statement.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
pub struct QueryResult {
    /// Column names, empty when the statement returned no rows.
    pub columns: Vec<String>,
    /// Rows in column order; empty when the statement returned no rows.
    pub rows: Vec<Vec<Value>>,
    /// Number of rows changed by an INSERT, UPDATE or DELETE.
    pub rows_affected: u64,
    /// Row id created by the most recent INSERT, or 0.
    pub last_insert_rowid: i64,
}

/// Result of [`init`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct MigrationResult {
    /// Migrations that ran during this call.
    pub applied: usize,
    /// Migrations that had already run and were skipped.
    pub skipped: usize,
    /// Migrations supplied by the caller.
    pub total: usize,
}

/// Applies migrations that have not run yet.
pub async fn init(
    ctx: &Context,
    app_id: &str,
    session: bool,
    migrations: &[String],
) -> io::Result<MigrationResult> {
    let path = database_path(ctx, app_id, session).await?;
    let migrations = migrations.to_vec();

    spawn_db(move || init_sync(&path, &migrations)).await
}

/// Runs statements in order, one result per statement.
pub async fn run_queries(
    ctx: &Context,
    app_id: &str,
    session: bool,
    is_from_agent: bool,
    queries: Vec<QueryInput>,
    transaction: bool,
) -> io::Result<Vec<QueryResult>> {
    if is_from_agent && !session {
        ensure_agent_live_data_access(ctx, app_id).await?;
    }

    let path = database_path(ctx, app_id, session).await?;

    spawn_db(move || run_queries_sync(&path, &queries, transaction)).await
}

/// Verifies that the user granted the agent access to the app's live database.
async fn ensure_agent_live_data_access(ctx: &Context, app_id: &str) -> io::Result<()> {
    let settings = settings::get(ctx, app_id, false).await?;

    if !settings.database.agent_live_data_access_allowed {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!(
                "agent access to app `{app_id}` live data is disabled. See the \
                 `app-databases` skill for more details."
            ),
        ));
    }

    Ok(())
}

/// Deletes an app or session database, returning whether it existed.
pub async fn delete(ctx: &Context, app_id: &str, session: bool) -> io::Result<bool> {
    let path = database_path(ctx, app_id, session).await?;

    match fs::remove_file(&path).await {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

/// Resolves the database file for an app or its open edit session.
async fn database_path(ctx: &Context, app_id: &str, session: bool) -> io::Result<PathBuf> {
    if session {
        ensure_valid_app_id(app_id)?;

        let session_dir = ctx.sessions_dir().join(app_id);

        if !is_dir(&session_dir.join(SOURCE_DIRECTORY)).await {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("app `{app_id}` is not being edited; call start_session first"),
            ));
        }

        return Ok(session_dir.join(DATABASE_FILE));
    }

    let app_dir = ensure_app_exists(ctx, app_id).await?;

    Ok(app_dir.join(DATABASE_FILE))
}

fn init_sync(path: &Path, migrations: &[String]) -> io::Result<MigrationResult> {
    let mut connection = Connection::open(path).map_err(database_error)?;
    configure(&connection).map_err(database_error)?;
    create_migrations_table(&connection).map_err(database_error)?;

    let applied_migrations = load_applied_migrations(&connection).map_err(database_error)?;
    let max_applied = applied_migrations.keys().max().copied().unwrap_or(0);

    if max_applied > migrations.len() as i64 {
        return Err(migration_error(format!(
            "database has {max_applied} applied migrations but only {} are provided; \
             migrations cannot be removed or reordered",
            migrations.len()
        )));
    }

    let mut applied = 0;
    let mut skipped = 0;

    for (index, migration) in migrations.iter().enumerate() {
        let id = (index + 1) as i64;
        let checksum = migration_checksum(migration);

        match applied_migrations.get(&id) {
            Some(stored) if stored == &checksum => {
                skipped += 1;
            }
            Some(_) => {
                return Err(migration_error(format!(
                    "migration {id} was modified after it was applied; add a new migration instead"
                )));
            }
            None if id <= max_applied => {
                return Err(migration_error(format!(
                    "migration {id} is missing but later migrations were already applied; \
                     migrations cannot be removed or reordered"
                )));
            }
            None => {
                let transaction = connection.transaction().map_err(database_error)?;
                transaction
                    .execute_batch(migration)
                    .map_err(database_error)?;
                transaction
                    .execute(
                        &format!(
                            "INSERT INTO {MIGRATIONS_TABLE} (id, checksum, applied_at) \
                             VALUES (?1, ?2, ?3)"
                        ),
                        params![id, checksum, now_millis()],
                    )
                    .map_err(database_error)?;
                transaction.commit().map_err(database_error)?;

                applied += 1;
            }
        }
    }

    Ok(MigrationResult {
        applied,
        skipped,
        total: migrations.len(),
    })
}

fn create_migrations_table(connection: &Connection) -> rusqlite::Result<()> {
    connection.execute_batch(&format!(
        "CREATE TABLE IF NOT EXISTS {MIGRATIONS_TABLE} (
            id INTEGER PRIMARY KEY,
            checksum TEXT NOT NULL,
            applied_at INTEGER NOT NULL
        );"
    ))
}

fn load_applied_migrations(connection: &Connection) -> rusqlite::Result<HashMap<i64, String>> {
    let mut statement =
        connection.prepare(&format!("SELECT id, checksum FROM {MIGRATIONS_TABLE}"))?;
    let rows = statement.query_map([], |row| {
        Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
    })?;

    let mut migrations = HashMap::new();

    for row in rows {
        let (id, checksum) = row?;
        migrations.insert(id, checksum);
    }

    Ok(migrations)
}

fn migration_checksum(sql: &str) -> String {
    // FNV-1a is stable and sufficient for detecting edited migrations.
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;

    for byte in sql.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }

    format!("{hash:016x}")
}

fn database_error(error: rusqlite::Error) -> io::Error {
    io::Error::other(error.to_string())
}

fn migration_error(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

fn run_queries_sync(
    path: &Path,
    queries: &[QueryInput],
    transaction: bool,
) -> rusqlite::Result<Vec<QueryResult>> {
    let mut connection = Connection::open(path)?;
    configure(&connection)?;

    if !transaction {
        return queries
            .iter()
            .map(|query| run_on(&connection, query))
            .collect();
    }

    let tx = connection.transaction()?;
    let mut results = Vec::with_capacity(queries.len());

    for query in queries {
        results.push(run_on(&tx, query)?);
    }

    tx.commit()?;

    Ok(results)
}

fn configure(connection: &Connection) -> rusqlite::Result<()> {
    connection.execute_batch("PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;")
}

fn run_on(connection: &Connection, query: &QueryInput) -> rusqlite::Result<QueryResult> {
    let (sql, params) = query.parts();
    let params = to_sql_params(params);
    let mut statement = connection.prepare(sql)?;
    let columns = statement
        .column_names()
        .into_iter()
        .map(str::to_owned)
        .collect::<Vec<_>>();

    if columns.is_empty() {
        let rows_affected = statement.execute(params_from_iter(params.iter()))? as u64;

        return Ok(QueryResult {
            columns,
            rows: Vec::new(),
            rows_affected,
            last_insert_rowid: connection.last_insert_rowid(),
        });
    }

    let mut rows = statement.query(params_from_iter(params.iter()))?;
    let mut values = Vec::new();

    while let Some(row) = rows.next()? {
        let mut row_values = Vec::with_capacity(columns.len());

        for index in 0..columns.len() {
            row_values.push(sql_value_to_json(row.get_ref(index)?));
        }

        values.push(row_values);
    }

    Ok(QueryResult {
        columns,
        rows: values,
        rows_affected: 0,
        last_insert_rowid: connection.last_insert_rowid(),
    })
}

fn to_sql_params(values: &[Value]) -> Vec<SqlValue> {
    values.iter().map(json_to_sql).collect()
}

fn json_to_sql(value: &Value) -> SqlValue {
    match value {
        Value::Null => SqlValue::Null,
        Value::Bool(value) => SqlValue::Integer(i64::from(*value)),
        Value::Number(value) => {
            if let Some(integer) = value.as_i64() {
                SqlValue::Integer(integer)
            } else if let Some(integer) = value.as_u64() {
                SqlValue::Integer(i64::try_from(integer).unwrap_or(i64::MAX))
            } else {
                SqlValue::Real(value.as_f64().unwrap_or_default())
            }
        }
        Value::String(value) => SqlValue::Text(value.clone()),
        Value::Array(bytes)
            if bytes
                .iter()
                .all(|byte| byte.as_u64().is_some_and(|v| v <= 255)) =>
        {
            SqlValue::Blob(
                bytes
                    .iter()
                    .map(|byte| byte.as_u64().unwrap_or_default() as u8)
                    .collect(),
            )
        }
        value => SqlValue::Text(value.to_string()),
    }
}

fn sql_value_to_json(value: rusqlite::types::ValueRef<'_>) -> Value {
    use rusqlite::types::ValueRef;

    match value {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(value) => Value::from(value),
        ValueRef::Real(value) => serde_json::Number::from_f64(value)
            .map(Value::Number)
            .unwrap_or(Value::Null),
        ValueRef::Text(value) => Value::String(String::from_utf8_lossy(value).into_owned()),
        ValueRef::Blob(value) => {
            Value::Array(value.iter().map(|byte| Value::from(*byte)).collect())
        }
    }
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|duration| i64::try_from(duration.as_millis()).ok())
        .unwrap_or_default()
}

async fn spawn_db<T, E, F>(task: F) -> io::Result<T>
where
    T: Send + 'static,
    E: std::fmt::Display + Send + 'static,
    F: FnOnce() -> Result<T, E> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(task)
        .await
        .map_err(|error| io::Error::other(format!("database task failed: {error}")))?
        .map_err(|error| io::Error::other(format!("database error: {error}")))
}

#[cfg(test)]
mod tests {
    use std::{fs as std_fs, path::PathBuf};

    use super::*;
    use crate::services::{
        apps::{APP_ID_PREFIX, SOURCE_DIRECTORY},
        settings::AppSettings,
    };
    use uuid::Uuid;

    fn temp_data_dir() -> PathBuf {
        std::env::temp_dir().join(format!(
            "microapps-database-test-{}-{}",
            std::process::id(),
            Uuid::new_v4()
        ))
    }

    fn add_app(data_dir: &Path) -> String {
        let app_id = format!("{APP_ID_PREFIX}{}", Uuid::new_v4());
        let source_dir = data_dir.join("apps").join(&app_id).join(SOURCE_DIRECTORY);

        std_fs::create_dir_all(&source_dir).expect("create source dir");
        std_fs::write(source_dir.join("index.html"), "<h1>app</h1>").expect("write index");

        app_id
    }

    fn add_session(data_dir: &Path, app_id: &str) {
        let source_dir = data_dir
            .join("sessions")
            .join(app_id)
            .join(SOURCE_DIRECTORY);

        std_fs::create_dir_all(&source_dir).expect("create session source dir");
        std_fs::write(source_dir.join("index.html"), "<h1>draft</h1>").expect("write index");
    }

    fn context(data_dir: &Path) -> Context {
        Context::for_test(data_dir)
    }

    #[test]
    fn applies_only_new_migrations() {
        let data_dir = temp_data_dir();
        let app_id = add_app(&data_dir);
        let ctx = context(&data_dir);

        let migrations = vec![
            "CREATE TABLE notes (id INTEGER PRIMARY KEY, body TEXT NOT NULL);".to_owned(),
            "ALTER TABLE notes ADD COLUMN created_at INTEGER;".to_owned(),
        ];

        let first = tauri::async_runtime::block_on(init(&ctx, &app_id, false, &migrations))
            .expect("apply migrations");
        assert_eq!(
            first,
            MigrationResult {
                applied: 2,
                skipped: 0,
                total: 2,
            }
        );

        let second = tauri::async_runtime::block_on(init(&ctx, &app_id, false, &migrations))
            .expect("reapply migrations");
        assert_eq!(
            second,
            MigrationResult {
                applied: 0,
                skipped: 2,
                total: 2,
            }
        );

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn rejects_forked_migration_lists() {
        let data_dir = temp_data_dir();
        let app_id = add_app(&data_dir);
        let ctx = context(&data_dir);
        let first = "CREATE TABLE notes (id INTEGER PRIMARY KEY, body TEXT);".to_owned();
        let second = "ALTER TABLE notes ADD COLUMN created_at INTEGER;".to_owned();

        tauri::async_runtime::block_on(init(
            &ctx,
            &app_id,
            false,
            &[first.clone(), second.clone()],
        ))
        .expect("apply migrations");

        let modified = "ALTER TABLE notes ADD COLUMN updated_at INTEGER;".to_owned();
        assert!(
            tauri::async_runtime::block_on(init(&ctx, &app_id, false, &[first.clone(), modified]))
                .is_err(),
            "editing an applied migration must be rejected"
        );

        assert!(
            tauri::async_runtime::block_on(init(&ctx, &app_id, false, &[second.clone()])).is_err(),
            "removing an applied migration must be rejected"
        );

        let inserted = "CREATE TABLE other (id INTEGER);".to_owned();
        assert!(
            tauri::async_runtime::block_on(init(&ctx, &app_id, false, &[inserted, first, second]))
                .is_err(),
            "inserting a migration before applied ones must be rejected"
        );

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn runs_queries_and_returns_rows() {
        let data_dir = temp_data_dir();
        let app_id = add_app(&data_dir);
        let ctx = context(&data_dir);

        tauri::async_runtime::block_on(init(
            &ctx,
            &app_id,
            false,
            &["CREATE TABLE notes (id INTEGER PRIMARY KEY, body TEXT NOT NULL);".to_owned()],
        ))
        .expect("apply migration");

        let results = tauri::async_runtime::block_on(run_queries(
            &ctx,
            &app_id,
            false,
            false,
            vec![
                QueryInput::Statement {
                    sql: "INSERT INTO notes (body) VALUES (?1)".to_owned(),
                    params: vec![Value::String("hello".to_owned())],
                },
                QueryInput::Sql("SELECT id, body FROM notes".to_owned()),
            ],
            true,
        ))
        .expect("run queries");

        assert_eq!(results[0].rows_affected, 1);
        assert_eq!(results[0].last_insert_rowid, 1);
        assert_eq!(results[1].columns, ["id", "body"]);
        assert_eq!(
            results[1].rows,
            [vec![Value::from(1), Value::String("hello".to_owned())]]
        );

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn rolls_back_a_failed_batch() {
        let data_dir = temp_data_dir();
        let app_id = add_app(&data_dir);
        let ctx = context(&data_dir);

        tauri::async_runtime::block_on(init(
            &ctx,
            &app_id,
            false,
            &["CREATE TABLE notes (body TEXT);".to_owned()],
        ))
        .expect("apply migration");

        let failed = tauri::async_runtime::block_on(run_queries(
            &ctx,
            &app_id,
            false,
            false,
            vec![
                QueryInput::Sql("INSERT INTO notes VALUES ('transactional')".to_owned()),
                QueryInput::Sql("INSERT INTO missing VALUES ('bad')".to_owned()),
            ],
            true,
        ));
        assert!(failed.is_err(), "the invalid statement must fail the batch");

        let rows = tauri::async_runtime::block_on(run_queries(
            &ctx,
            &app_id,
            false,
            false,
            vec![QueryInput::Sql("SELECT body FROM notes".to_owned())],
            true,
        ))
        .expect("read rows");
        assert!(
            rows[0].rows.is_empty(),
            "a failed transactional batch must not commit"
        );

        let failed = tauri::async_runtime::block_on(run_queries(
            &ctx,
            &app_id,
            false,
            false,
            vec![
                QueryInput::Sql("INSERT INTO notes VALUES ('autocommit')".to_owned()),
                QueryInput::Sql("INSERT INTO missing VALUES ('bad')".to_owned()),
            ],
            false,
        ));
        assert!(failed.is_err());

        let rows = tauri::async_runtime::block_on(run_queries(
            &ctx,
            &app_id,
            false,
            false,
            vec![QueryInput::Sql("SELECT body FROM notes".to_owned())],
            true,
        ))
        .expect("read rows");
        assert_eq!(
            rows[0].rows,
            [vec![Value::String("autocommit".to_owned())]],
            "without a transaction, earlier statements stay committed"
        );

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn keeps_session_and_app_databases_separate() {
        let data_dir = temp_data_dir();
        let app_id = add_app(&data_dir);
        add_session(&data_dir, &app_id);
        let ctx = context(&data_dir);
        let migration = ["CREATE TABLE notes (body TEXT);".to_owned()];

        tauri::async_runtime::block_on(init(&ctx, &app_id, false, &migration)).expect("app init");
        tauri::async_runtime::block_on(run_queries(
            &ctx,
            &app_id,
            false,
            false,
            vec![QueryInput::Sql(
                "INSERT INTO notes VALUES ('live')".to_owned(),
            )],
            true,
        ))
        .expect("insert live");

        tauri::async_runtime::block_on(init(&ctx, &app_id, true, &migration))
            .expect("session init");

        let session_rows = tauri::async_runtime::block_on(run_queries(
            &ctx,
            &app_id,
            true,
            false,
            vec![QueryInput::Sql("SELECT body FROM notes".to_owned())],
            true,
        ))
        .expect("read session");
        assert!(
            session_rows[0].rows.is_empty(),
            "a new session starts empty"
        );

        tauri::async_runtime::block_on(run_queries(
            &ctx,
            &app_id,
            true,
            false,
            vec![QueryInput::Sql(
                "INSERT INTO notes VALUES ('draft')".to_owned(),
            )],
            true,
        ))
        .expect("insert draft");

        let app_rows = tauri::async_runtime::block_on(run_queries(
            &ctx,
            &app_id,
            false,
            false,
            vec![QueryInput::Sql("SELECT body FROM notes".to_owned())],
            true,
        ))
        .expect("read app");
        assert_eq!(
            app_rows[0].rows,
            [vec![Value::String("live".to_owned())]],
            "session data must never reach the app database"
        );

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn enforces_agent_access_to_live_data() {
        let data_dir = temp_data_dir();
        let app_id = add_app(&data_dir);
        let ctx = context(&data_dir);
        let migration = ["CREATE TABLE notes (body TEXT);".to_owned()];

        tauri::async_runtime::block_on(init(&ctx, &app_id, false, &migration))
            .expect("apply migration");

        let queries = vec![QueryInput::Sql("SELECT body FROM notes".to_owned())];

        let error = tauri::async_runtime::block_on(run_queries(
            &ctx,
            &app_id,
            false,
            true,
            queries.clone(),
            true,
        ))
        .expect_err("live access must be denied by default");
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);

        tauri::async_runtime::block_on(settings::put(
            &ctx,
            &app_id,
            AppSettings {
                database: DatabaseSettings {
                    agent_live_data_access_allowed: true,
                },
                ..AppSettings::default()
            },
        ))
        .expect("grant live access");

        let results =
            tauri::async_runtime::block_on(run_queries(&ctx, &app_id, false, true, queries, true))
                .expect("live access should be allowed");
        assert_eq!(results[0].columns, ["body"]);
        assert!(results[0].rows.is_empty());

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn deletes_a_database() {
        let data_dir = temp_data_dir();
        let app_id = add_app(&data_dir);
        let ctx = context(&data_dir);

        tauri::async_runtime::block_on(init(
            &ctx,
            &app_id,
            false,
            &["CREATE TABLE notes (body TEXT);".to_owned()],
        ))
        .expect("apply migration");

        assert!(
            tauri::async_runtime::block_on(delete(&ctx, &app_id, false)).expect("delete database")
        );
        assert!(
            !tauri::async_runtime::block_on(delete(&ctx, &app_id, false))
                .expect("delete missing database")
        );

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn rejects_unknown_apps_and_sessions() {
        let data_dir = temp_data_dir();
        std_fs::create_dir_all(&data_dir).expect("create temp data dir");
        let ctx = context(&data_dir);
        let unknown = format!("{APP_ID_PREFIX}{}", Uuid::new_v4());

        assert!(
            tauri::async_runtime::block_on(init(&ctx, &unknown, false, &[])).is_err(),
            "an unknown app cannot be opened"
        );
        assert!(
            tauri::async_runtime::block_on(init(&ctx, &unknown, true, &[])).is_err(),
            "a closed session cannot be opened"
        );
        assert!(
            tauri::async_runtime::block_on(init(&ctx, "not-an-app-id", false, &[])).is_err(),
            "invalid ids are rejected"
        );

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }
}
