//! Optional per-app SQLite databases.

use std::{
    collections::HashMap,
    io,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use rmcp::schemars;
use rusqlite::{
    Connection,
    config::DbConfig,
    hooks::{AuthAction, AuthContext, Authorization},
    limits::Limit,
    params, params_from_iter,
    types::Value as SqlValue,
};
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

/// Table that stores small runtime-maintained key/value metadata.
const METADATA_TABLE: &str = "_microapps_metadata";

/// Metadata key recording when the database was last compacted.
const LAST_COMPACTION_KEY: &str = "last_compaction";

/// Maximum time one query batch may spend executing SQL.
const QUERY_TIMEOUT: Duration = Duration::from_secs(10);

/// Maximum time one migration batch may spend executing SQL.
const MIGRATION_TIMEOUT: Duration = Duration::from_secs(60);

/// Maximum time automatic compaction may spend executing SQL.
const COMPACTION_TIMEOUT: Duration = Duration::from_secs(120);

/// Minimum time between automatic compactions.
const COMPACTION_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);

/// SQLite virtual machine instructions between deadline checks.
const PROGRESS_INTERVAL: i32 = 10_000;

/// Maximum size of one SQL statement, in bytes.
const MAX_SQL_BYTES: usize = 2 * 1024 * 1024;

/// Maximum migrations accepted in one `init` call.
const MAX_MIGRATIONS: usize = 2_000;

/// Maximum statements accepted in one `run_queries` call.
const MAX_STATEMENTS_PER_CALL: usize = 200;

/// Maximum rows returned by one statement.
const MAX_ROWS_PER_STATEMENT: usize = 25_000;

/// Maximum columns returned by one statement.
const MAX_COLUMNS_PER_STATEMENT: usize = 512;

/// Maximum size of one value returned by a statement, in bytes.
const MAX_CELL_BYTES: usize = 16 * 1024 * 1024;

/// Maximum estimated serialized size of one statement's result, in bytes.
/// BLOBs count at their JSON-array expansion cost.
const MAX_RESULT_BYTES: usize = 32 * 1024 * 1024;

/// Maximum estimated serialized size of all results in one batch, in bytes.
const MAX_BATCH_RESULT_BYTES: usize = 64 * 1024 * 1024;

/// Maximum size of any string, BLOB or row, in bytes.
const SQLITE_LENGTH_LIMIT: i32 = MAX_CELL_BYTES as i32;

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
    create_system_tables(path)?;
    let result = run_migrations(path, migrations)?;
    run_compaction(path)?;

    Ok(result)
}

fn create_system_tables(path: &Path) -> io::Result<()> {
    let (connection, _deadline) =
        open_connection(path, MIGRATION_TIMEOUT).map_err(database_error)?;

    connection
        .execute_batch(&format!(
            "CREATE TABLE IF NOT EXISTS {MIGRATIONS_TABLE} (
                id INTEGER PRIMARY KEY,
                checksum TEXT NOT NULL,
                applied_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS {METADATA_TABLE} (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );"
        ))
        .map_err(database_error)?;

    Ok(())
}

fn run_migrations(path: &Path, migrations: &[String]) -> io::Result<MigrationResult> {
    if migrations.len() > MAX_MIGRATIONS {
        return Err(migration_error(format!(
            "a migration batch may contain at most {MAX_MIGRATIONS} migrations"
        )));
    }

    for (index, migration) in migrations.iter().enumerate() {
        if migration.len() > MAX_SQL_BYTES {
            return Err(migration_error(format!(
                "migration {} is larger than the {MAX_SQL_BYTES} byte limit",
                index + 1
            )));
        }
    }

    let (mut connection, deadline) =
        open_connection(path, MIGRATION_TIMEOUT).map_err(database_error)?;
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
                    .map_err(|error| database_error(timeout_if_expired(error, deadline)))?;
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

fn last_compaction_at(connection: &Connection) -> rusqlite::Result<Option<i64>> {
    let mut statement = connection.prepare(&format!(
        "SELECT value FROM {METADATA_TABLE} WHERE key = ?1"
    ))?;
    let mut rows = statement.query(params![LAST_COMPACTION_KEY])?;

    let Some(row) = rows.next()? else {
        return Ok(None);
    };

    let value: String = row.get(0)?;

    Ok(value.parse().ok())
}

fn compaction_due(last_compaction: Option<i64>, now: i64) -> bool {
    let interval = COMPACTION_INTERVAL.as_millis() as i64;

    match last_compaction {
        Some(last) if last <= now => now - last >= interval,
        _ => true,
    }
}

/// Compacts the database on a trusted connection without app-issued SQL.
fn run_compaction(path: &Path) -> io::Result<()> {
    let (connection, deadline) =
        open_maintenance_connection(path, COMPACTION_TIMEOUT).map_err(database_error)?;
    let last_compaction = last_compaction_at(&connection).map_err(database_error)?;

    if !compaction_due(last_compaction, now_millis()) {
        return Ok(());
    }

    connection
        .execute_batch("PRAGMA optimize; VACUUM;")
        .map_err(|error| database_error(timeout_if_expired(error, deadline)))?;
    connection
        .execute(
            &format!(
                "INSERT INTO {METADATA_TABLE} (key, value) VALUES (?1, ?2) \
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value"
            ),
            params![LAST_COMPACTION_KEY, now_millis().to_string()],
        )
        .map_err(|error| database_error(timeout_if_expired(error, deadline)))?;

    Ok(())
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
    if queries.len() > MAX_STATEMENTS_PER_CALL {
        return Err(limit_error(format!(
            "a batch may contain at most {MAX_STATEMENTS_PER_CALL} statements"
        )));
    }

    let (mut connection, deadline) = open_connection(path, QUERY_TIMEOUT)?;

    if !transaction {
        return collect_results(&connection, queries, deadline);
    }

    let tx = connection.transaction()?;
    let results = collect_results(&tx, queries, deadline)?;

    tx.commit()?;

    Ok(results)
}

fn collect_results(
    connection: &Connection,
    queries: &[QueryInput],
    deadline: Instant,
) -> rusqlite::Result<Vec<QueryResult>> {
    let mut results = Vec::with_capacity(queries.len());
    let mut batch_bytes = 0usize;

    for query in queries {
        let (result, size) = run_on(connection, query, deadline)
            .map_err(|error| timeout_if_expired(error, deadline))?;

        batch_bytes = batch_bytes.saturating_add(size);

        if batch_bytes > MAX_BATCH_RESULT_BYTES {
            return Err(limit_error(format!(
                "query batch result is larger than the {MAX_BATCH_RESULT_BYTES} byte limit"
            )));
        }

        results.push(result);
    }

    Ok(results)
}

/// Opens a connection with defensive configuration and a deadline.
fn open_connection(path: &Path, timeout: Duration) -> rusqlite::Result<(Connection, Instant)> {
    let (mut connection, deadline) = open_configured_connection(path, timeout)?;
    connection.authorizer(Some(authorize))?;

    Ok((connection, deadline))
}

/// Opens a trusted connection for fixed host-issued maintenance statements.
fn open_maintenance_connection(
    path: &Path,
    timeout: Duration,
) -> rusqlite::Result<(Connection, Instant)> {
    let (connection, deadline) = open_configured_connection(path, timeout)?;
    // VACUUM attaches an internal temporary database, so leave room for it.
    connection.set_limit(Limit::SQLITE_LIMIT_ATTACHED, 1)?;

    Ok((connection, deadline))
}

fn open_configured_connection(
    path: &Path,
    timeout: Duration,
) -> rusqlite::Result<(Connection, Instant)> {
    let mut connection = Connection::open(path)?;
    configure(&connection)?;

    let deadline = Instant::now() + timeout;
    connection.progress_handler(PROGRESS_INTERVAL, Some(move || Instant::now() >= deadline))?;

    Ok((connection, deadline))
}

fn configure(connection: &Connection) -> rusqlite::Result<()> {
    connection.set_db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)?;
    connection.set_db_config(DbConfig::SQLITE_DBCONFIG_TRUSTED_SCHEMA, false)?;
    connection.set_limit(Limit::SQLITE_LIMIT_ATTACHED, 0)?;
    connection.set_limit(Limit::SQLITE_LIMIT_LENGTH, SQLITE_LENGTH_LIMIT)?;
    connection.set_limit(Limit::SQLITE_LIMIT_SQL_LENGTH, MAX_SQL_BYTES as i32)?;
    connection.set_limit(Limit::SQLITE_LIMIT_COLUMN, 1_000)?;
    connection.set_limit(Limit::SQLITE_LIMIT_EXPR_DEPTH, 500)?;
    connection.set_limit(Limit::SQLITE_LIMIT_COMPOUND_SELECT, 50)?;
    connection.set_limit(Limit::SQLITE_LIMIT_VARIABLE_NUMBER, 1_000)?;
    connection.set_limit(Limit::SQLITE_LIMIT_TRIGGER_DEPTH, 50)?;

    connection.execute_batch("PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;")
}

/// Allows only actions an app may perform on its own database.
fn authorize(context: AuthContext<'_>) -> Authorization {
    match context.action {
        AuthAction::Pragma { pragma_name, .. } => authorize_pragma(pragma_name),
        AuthAction::Function { function_name } => authorize_function(function_name),
        AuthAction::CreateVtable { module_name, .. }
        | AuthAction::DropVtable { module_name, .. } => authorize_module(module_name),
        AuthAction::AlterTable { .. }
        | AuthAction::Analyze { .. }
        | AuthAction::CreateIndex { .. }
        | AuthAction::CreateTable { .. }
        | AuthAction::CreateTempIndex { .. }
        | AuthAction::CreateTempTable { .. }
        | AuthAction::CreateTempTrigger { .. }
        | AuthAction::CreateTempView { .. }
        | AuthAction::CreateTrigger { .. }
        | AuthAction::CreateView { .. }
        | AuthAction::Delete { .. }
        | AuthAction::DropIndex { .. }
        | AuthAction::DropTable { .. }
        | AuthAction::DropTempIndex { .. }
        | AuthAction::DropTempTable { .. }
        | AuthAction::DropTempTrigger { .. }
        | AuthAction::DropTempView { .. }
        | AuthAction::DropTrigger { .. }
        | AuthAction::DropView { .. }
        | AuthAction::Insert { .. }
        | AuthAction::Read { .. }
        | AuthAction::Recursive
        | AuthAction::Reindex { .. }
        | AuthAction::Savepoint { .. }
        | AuthAction::Select
        | AuthAction::Transaction { .. }
        | AuthAction::Update { .. } => Authorization::Allow,
        // `Attach`, `Detach` and any action a newer rusqlite reports stay denied.
        _ => Authorization::Deny,
    }
}

/// Allows pragmas an app may set or read; everything else is denied.
fn authorize_pragma(name: &str) -> Authorization {
    const ALLOWED: &[&str] = &[
        // Database-local configuration.
        "application_id",
        "auto_vacuum",
        "automatic_index",
        "busy_timeout",
        "cache_size",
        "cache_spill",
        "case_sensitive_like",
        "checkpoint_fullfsync",
        "defer_foreign_keys",
        "foreign_keys",
        "fullfsync",
        "ignore_check_constraints",
        "journal_mode",
        "journal_size_limit",
        "legacy_alter_table",
        "legacy_file_format",
        "locking_mode",
        "max_page_count",
        "mmap_size",
        "page_size",
        "query_only",
        "read_uncommitted",
        "recursive_triggers",
        "reverse_unordered_selects",
        "secure_delete",
        "synchronous",
        "temp_store",
        "user_version",
        "wal_autocheckpoint",
        // Introspection and in-database maintenance.
        "analysis_limit",
        "collation_list",
        "compile_options",
        "data_version",
        "database_list",
        "foreign_key_check",
        "foreign_key_list",
        "freelist_count",
        "function_list",
        "index_info",
        "index_list",
        "index_xinfo",
        "incremental_vacuum",
        "integrity_check",
        "module_list",
        "optimize",
        "page_count",
        "pragma_list",
        "quick_check",
        "shrink_memory",
        "table_info",
        "table_list",
        "table_xinfo",
        "wal_checkpoint",
    ];

    if ALLOWED
        .iter()
        .any(|allowed| name.eq_ignore_ascii_case(allowed))
    {
        Authorization::Allow
    } else {
        Authorization::Deny
    }
}

fn authorize_function(name: &str) -> Authorization {
    const DENIED: &[&str] = &[
        "edit",
        "fts3_tokenizer",
        "load_extension",
        "readfile",
        "sqlar_compress",
        "sqlar_uncompress",
        "writefile",
    ];

    if DENIED
        .iter()
        .any(|denied| name.eq_ignore_ascii_case(denied))
    {
        Authorization::Deny
    } else {
        Authorization::Allow
    }
}

fn authorize_module(name: &str) -> Authorization {
    const DENIED: &[&str] = &["fsdir", "sqlar", "zipfile"];

    if DENIED
        .iter()
        .any(|denied| name.eq_ignore_ascii_case(denied))
    {
        Authorization::Deny
    } else {
        Authorization::Allow
    }
}

fn run_on(
    connection: &Connection,
    query: &QueryInput,
    deadline: Instant,
) -> rusqlite::Result<(QueryResult, usize)> {
    if Instant::now() >= deadline {
        return Err(timeout_error());
    }

    let (sql, params) = query.parts();

    if sql.len() > MAX_SQL_BYTES {
        return Err(limit_error(format!(
            "SQL statement is larger than the {MAX_SQL_BYTES} byte limit"
        )));
    }

    let params = to_sql_params(params);
    let mut statement = connection.prepare(sql)?;
    let columns = statement
        .column_names()
        .into_iter()
        .map(str::to_owned)
        .collect::<Vec<_>>();

    if columns.len() > MAX_COLUMNS_PER_STATEMENT {
        return Err(limit_error(format!(
            "query returned {} columns; the limit is {MAX_COLUMNS_PER_STATEMENT}",
            columns.len()
        )));
    }

    if columns.is_empty() {
        let rows_affected = statement.execute(params_from_iter(params.iter()))? as u64;

        return Ok((
            QueryResult {
                columns,
                rows: Vec::new(),
                rows_affected,
                last_insert_rowid: connection.last_insert_rowid(),
            },
            0,
        ));
    }

    let mut rows = statement.query(params_from_iter(params.iter()))?;
    let mut values = Vec::new();
    let mut result_bytes = 0usize;

    while let Some(row) = rows.next()? {
        if values.len() >= MAX_ROWS_PER_STATEMENT {
            return Err(limit_error(format!(
                "query returned more than {MAX_ROWS_PER_STATEMENT} rows; add a LIMIT clause"
            )));
        }

        let mut row_values = Vec::with_capacity(columns.len());
        let mut row_bytes = 0usize;

        for index in 0..columns.len() {
            let value = row.get_ref(index)?;
            let size = sql_value_size(&value);

            if size > MAX_CELL_BYTES {
                return Err(limit_error(format!(
                    "query returned a {size} byte value; the limit is {MAX_CELL_BYTES} bytes"
                )));
            }

            row_bytes = row_bytes.saturating_add(sql_value_cost(&value));
            row_values.push(sql_value_to_json(value));
        }

        result_bytes = result_bytes.saturating_add(row_bytes);

        if result_bytes > MAX_RESULT_BYTES {
            return Err(limit_error(format!(
                "query result is larger than the {MAX_RESULT_BYTES} byte limit"
            )));
        }

        values.push(row_values);
    }

    Ok((
        QueryResult {
            columns,
            rows: values,
            rows_affected: 0,
            last_insert_rowid: connection.last_insert_rowid(),
        },
        result_bytes,
    ))
}

fn sql_value_size(value: &rusqlite::types::ValueRef<'_>) -> usize {
    use rusqlite::types::ValueRef;

    match value {
        ValueRef::Null => 0,
        ValueRef::Integer(_) | ValueRef::Real(_) => 8,
        ValueRef::Text(bytes) => bytes.len(),
        ValueRef::Blob(bytes) => bytes.len(),
    }
}

fn sql_value_cost(value: &rusqlite::types::ValueRef<'_>) -> usize {
    use rusqlite::types::ValueRef;

    match value {
        // A BLOB becomes one JSON number per byte.
        ValueRef::Blob(bytes) => bytes.len().saturating_mul(16),
        _ => sql_value_size(value),
    }
}

fn sqlite_error(code: i32, message: impl Into<String>) -> rusqlite::Error {
    rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(code), Some(message.into()))
}

fn limit_error(message: impl Into<String>) -> rusqlite::Error {
    sqlite_error(rusqlite::ffi::SQLITE_TOOBIG, message)
}

fn timeout_error() -> rusqlite::Error {
    sqlite_error(
        rusqlite::ffi::SQLITE_INTERRUPT,
        "SQL exceeded the time limit",
    )
}

/// Reports a failed statement as a timeout if its deadline has passed.
fn timeout_if_expired(error: rusqlite::Error, deadline: Instant) -> rusqlite::Error {
    if Instant::now() >= deadline {
        timeout_error()
    } else {
        error
    }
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

    fn assert_denied(error: &io::Error) {
        let message = error.to_string();
        assert!(
            message.contains("not authorized")
                || message.contains("authorization denied")
                || message.contains("too many attached databases"),
            "unexpected error: {message}"
        );
    }

    fn seed_outside_database(path: &Path) {
        let connection = Connection::open(path).expect("open outside database");
        connection
            .execute_batch(
                "CREATE TABLE secrets (value TEXT);
                 INSERT INTO secrets VALUES ('HOST_SECRET_XYZ');",
            )
            .expect("seed outside database");
    }

    #[test]
    fn blocks_filesystem_sql_in_live_databases() {
        let data_dir = temp_data_dir();
        let app_id = add_app(&data_dir);
        let ctx = context(&data_dir);
        let outside = data_dir.join("outside.sqlite");
        seed_outside_database(&outside);

        let queries = vec![
            QueryInput::Sql(format!("ATTACH DATABASE '{}' AS stolen", outside.display())),
            QueryInput::Sql("SELECT value FROM stolen.secrets".to_owned()),
        ];

        let error = tauri::async_runtime::block_on(run_queries(
            &ctx, &app_id, false, false, queries, false,
        ))
        .expect_err("ATTACH must be rejected");
        assert_denied(&error);

        let error = tauri::async_runtime::block_on(run_queries(
            &ctx,
            &app_id,
            false,
            false,
            vec![QueryInput::Statement {
                sql: "ATTACH DATABASE ?1 AS stolen".to_owned(),
                params: vec![Value::String(outside.display().to_string())],
            }],
            false,
        ))
        .expect_err("parameterised ATTACH must be rejected");
        assert_denied(&error);

        let error = tauri::async_runtime::block_on(run_queries(
            &ctx,
            &app_id,
            false,
            false,
            vec![QueryInput::Sql("DETACH DATABASE stolen".to_owned())],
            false,
        ))
        .expect_err("DETACH must be rejected");
        assert_denied(&error);

        let vacuum_target = data_dir.join("vacuum-escape.sqlite");
        let error = tauri::async_runtime::block_on(run_queries(
            &ctx,
            &app_id,
            false,
            false,
            vec![QueryInput::Sql(format!(
                "VACUUM INTO '{}'",
                vacuum_target.display()
            ))],
            false,
        ))
        .expect_err("VACUUM INTO must be rejected");
        assert_denied(&error);
        assert!(
            !vacuum_target.exists(),
            "VACUUM INTO must not create a file outside the app"
        );

        let error = tauri::async_runtime::block_on(run_queries(
            &ctx,
            &app_id,
            false,
            false,
            vec![QueryInput::Sql("VACUUM".to_owned())],
            false,
        ))
        .expect_err("VACUUM must be rejected");
        assert_denied(&error);

        let error = tauri::async_runtime::block_on(run_queries(
            &ctx,
            &app_id,
            false,
            false,
            vec![QueryInput::Sql("PRAGMA writable_schema = ON".to_owned())],
            true,
        ))
        .expect_err("writable_schema must be rejected");
        assert_denied(&error);

        let error = tauri::async_runtime::block_on(run_queries(
            &ctx,
            &app_id,
            false,
            false,
            vec![QueryInput::Sql(format!(
                "PRAGMA temp_store_directory = '{}'",
                data_dir.display()
            ))],
            true,
        ))
        .expect_err("temp_store_directory must be rejected");
        assert_denied(&error);

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn blocks_filesystem_sql_in_sessions() {
        let data_dir = temp_data_dir();
        let app_id = add_app(&data_dir);
        add_session(&data_dir, &app_id);
        let ctx = context(&data_dir);
        let outside = data_dir.join("session-outside.sqlite");
        seed_outside_database(&outside);

        let error = tauri::async_runtime::block_on(run_queries(
            &ctx,
            &app_id,
            true,
            false,
            vec![QueryInput::Sql(format!(
                "ATTACH DATABASE '{}' AS stolen",
                outside.display()
            ))],
            false,
        ))
        .expect_err("session ATTACH must be rejected");
        assert_denied(&error);

        let vacuum_target = data_dir.join("session-vacuum.sqlite");
        let error = tauri::async_runtime::block_on(run_queries(
            &ctx,
            &app_id,
            true,
            false,
            vec![QueryInput::Sql(format!(
                "VACUUM INTO '{}'",
                vacuum_target.display()
            ))],
            false,
        ))
        .expect_err("session VACUUM INTO must be rejected");
        assert_denied(&error);
        assert!(
            !vacuum_target.exists(),
            "VACUUM INTO must not create a file outside the session"
        );

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn blocks_filesystem_sql_in_migrations() {
        let data_dir = temp_data_dir();
        let app_id = add_app(&data_dir);
        let ctx = context(&data_dir);

        let error = tauri::async_runtime::block_on(init(
            &ctx,
            &app_id,
            false,
            &["PRAGMA writable_schema = ON;".to_owned()],
        ))
        .expect_err("migrations must not change writable_schema");
        assert_denied(&error);

        let results = tauri::async_runtime::block_on(run_queries(
            &ctx,
            &app_id,
            false,
            false,
            vec![QueryInput::Sql(format!(
                "SELECT count(*) FROM {MIGRATIONS_TABLE}"
            ))],
            true,
        ))
        .expect("read migrations");
        assert_eq!(
            results[0].rows,
            [vec![Value::from(0)]],
            "a rejected migration must not be recorded"
        );

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn allows_safe_pragmas() {
        let data_dir = temp_data_dir();
        let app_id = add_app(&data_dir);
        let ctx = context(&data_dir);

        let results = tauri::async_runtime::block_on(run_queries(
            &ctx,
            &app_id,
            false,
            false,
            vec![
                QueryInput::Sql("PRAGMA user_version = 3".to_owned()),
                QueryInput::Sql("PRAGMA foreign_keys = ON".to_owned()),
                QueryInput::Sql("PRAGMA user_version".to_owned()),
            ],
            true,
        ))
        .expect("safe pragmas must be allowed");
        assert_eq!(results[2].rows, [vec![Value::from(3)]]);

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn allows_common_app_sql() {
        let data_dir = temp_data_dir();
        let app_id = add_app(&data_dir);
        let ctx = context(&data_dir);

        let statements = [
            "CREATE TABLE notes (id INTEGER PRIMARY KEY, body TEXT)",
            "CREATE INDEX notes_body ON notes (body)",
            "ALTER TABLE notes ADD COLUMN created_at TEXT",
            "CREATE VIEW recent AS SELECT * FROM notes",
            "CREATE TRIGGER notes_touch AFTER UPDATE ON notes BEGIN SELECT 1; END",
            "INSERT INTO notes (body, created_at) \
             VALUES (json_extract('{\"body\":\"hi\"}', '$.body'), date('now'))",
            "SELECT body, group_concat(id), strftime('%Y', created_at) \
             FROM notes GROUP BY body",
            "SELECT count(*) FROM json_each('[1, 2, 3]')",
            "SELECT count(*) FROM pragma_table_info('notes')",
            "PRAGMA table_info(notes)",
            "PRAGMA index_list(notes)",
            "PRAGMA integrity_check",
            "CREATE VIRTUAL TABLE notes_fts USING fts5(body)",
            "INSERT INTO notes_fts (body) SELECT body FROM notes",
            "SELECT rowid FROM notes_fts WHERE notes_fts MATCH 'hi'",
        ];

        for statement in statements {
            tauri::async_runtime::block_on(run_queries(
                &ctx,
                &app_id,
                false,
                false,
                vec![QueryInput::Sql(statement.to_owned())],
                true,
            ))
            .unwrap_or_else(|error| panic!("{statement} failed: {error}"));
        }

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn blocks_attach_for_agent_live_queries() {
        let data_dir = temp_data_dir();
        let app_id = add_app(&data_dir);
        let ctx = context(&data_dir);
        let outside = data_dir.join("agent-outside.sqlite");
        seed_outside_database(&outside);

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

        let error = tauri::async_runtime::block_on(run_queries(
            &ctx,
            &app_id,
            false,
            true,
            vec![QueryInput::Sql(format!(
                "ATTACH DATABASE '{}' AS stolen",
                outside.display()
            ))],
            false,
        ))
        .expect_err("agent ATTACH must be rejected");
        assert_denied(&error);

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn enforces_query_deadline() {
        let data_dir = temp_data_dir();
        let app_id = add_app(&data_dir);
        let path = data_dir.join("apps").join(&app_id).join(DATABASE_FILE);

        let (connection, deadline) =
            open_connection(&path, Duration::from_millis(100)).expect("open database");

        let error = run_on(
            &connection,
            &QueryInput::Sql(
                "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c) \
                 SELECT count(*) FROM c"
                    .to_owned(),
            ),
            deadline,
        )
        .map_err(|error| timeout_if_expired(error, deadline))
        .expect_err("the recursive query must time out");
        let message = error.to_string();
        assert!(
            message.contains("time limit") || message.contains("interrupted"),
            "unexpected error: {message}"
        );

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn caps_query_result_rows() {
        let data_dir = temp_data_dir();
        let app_id = add_app(&data_dir);
        let ctx = context(&data_dir);

        let error = tauri::async_runtime::block_on(run_queries(
            &ctx,
            &app_id,
            false,
            false,
            vec![QueryInput::Sql(format!(
                "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c \
                 WHERE x < {}) SELECT x FROM c",
                MAX_ROWS_PER_STATEMENT + 1
            ))],
            true,
        ))
        .expect_err("the row cap must reject oversized results");
        assert!(
            error.to_string().contains("more than"),
            "unexpected error: {error}"
        );

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn caps_query_batch_result_bytes() {
        let data_dir = temp_data_dir();
        let app_id = add_app(&data_dir);
        let ctx = context(&data_dir);

        let error = tauri::async_runtime::block_on(run_queries(
            &ctx,
            &app_id,
            false,
            false,
            vec![
                QueryInput::Sql(format!("SELECT zeroblob({})", MAX_RESULT_BYTES / 16)),
                QueryInput::Sql(format!("SELECT zeroblob({})", MAX_RESULT_BYTES / 16)),
                QueryInput::Sql(format!("SELECT zeroblob({})", MAX_RESULT_BYTES / 16)),
            ],
            true,
        ))
        .expect_err("the batch result cap must reject large combined results");
        assert!(
            error.to_string().contains("batch"),
            "unexpected error: {error}"
        );

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn caps_query_result_bytes() {
        let data_dir = temp_data_dir();
        let app_id = add_app(&data_dir);
        let ctx = context(&data_dir);

        let error = tauri::async_runtime::block_on(run_queries(
            &ctx,
            &app_id,
            false,
            false,
            vec![QueryInput::Sql(format!(
                "SELECT zeroblob({})",
                MAX_CELL_BYTES + 1
            ))],
            true,
        ))
        .expect_err("the value cap must reject oversized values");
        assert!(
            error.to_string().contains("byte") || error.to_string().contains("too big"),
            "unexpected error: {error}"
        );

        let error = tauri::async_runtime::block_on(run_queries(
            &ctx,
            &app_id,
            false,
            false,
            vec![QueryInput::Sql(format!(
                "SELECT zeroblob({})",
                MAX_RESULT_BYTES / 16 + 1
            ))],
            true,
        ))
        .expect_err("the serialized result cap must reject large BLOBs");
        assert!(
            error.to_string().contains("result"),
            "unexpected error: {error}"
        );

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn detects_when_compaction_is_due() {
        let now = 100_000_000_000;
        let interval = COMPACTION_INTERVAL.as_millis() as i64;

        assert!(compaction_due(None, now));
        assert!(compaction_due(Some(0), now));
        assert!(compaction_due(Some(now - interval), now));
        assert!(!compaction_due(Some(now - interval + 1), now));
        assert!(compaction_due(Some(now + 1), now));
    }

    #[test]
    fn compacts_database_when_last_compaction_is_stale() {
        let data_dir = temp_data_dir();
        let app_id = add_app(&data_dir);
        let ctx = context(&data_dir);
        let path = data_dir.join("apps").join(&app_id).join(DATABASE_FILE);
        let migration = ["CREATE TABLE notes (id INTEGER PRIMARY KEY, body BLOB);".to_owned()];

        tauri::async_runtime::block_on(init(&ctx, &app_id, false, &migration))
            .expect("initial init");

        let queries = (0..5)
            .map(|_| {
                QueryInput::Sql("INSERT INTO notes (body) VALUES (zeroblob(1000000))".to_owned())
            })
            .chain([QueryInput::Sql("DELETE FROM notes".to_owned())])
            .collect();

        tauri::async_runtime::block_on(run_queries(&ctx, &app_id, false, false, queries, true))
            .expect("insert and delete rows");

        let size_before = std_fs::metadata(&path).expect("database size").len();
        assert!(
            size_before > 1_000_000,
            "deleted rows should remain in the file before compaction"
        );

        tauri::async_runtime::block_on(run_queries(
            &ctx,
            &app_id,
            false,
            false,
            vec![QueryInput::Sql(format!(
                "UPDATE {METADATA_TABLE} SET value = '0' WHERE key = '{LAST_COMPACTION_KEY}'"
            ))],
            true,
        ))
        .expect("mark compaction stale");

        tauri::async_runtime::block_on(init(&ctx, &app_id, false, &migration))
            .expect("compact during init");

        let size_after = std_fs::metadata(&path).expect("database size").len();
        assert!(
            size_after < size_before / 2,
            "compaction should shrink the database from {size_before} to {size_after} bytes"
        );

        let results = tauri::async_runtime::block_on(run_queries(
            &ctx,
            &app_id,
            false,
            false,
            vec![QueryInput::Sql(format!(
                "SELECT value FROM {METADATA_TABLE} WHERE key = '{LAST_COMPACTION_KEY}'"
            ))],
            true,
        ))
        .expect("read last compaction");
        let last_compaction: i64 = results[0].rows[0][0]
            .as_str()
            .expect("last compaction is stored as text")
            .parse()
            .expect("last compaction is a timestamp");
        assert!(last_compaction > 0);

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn skips_compaction_until_interval_elapses() {
        let data_dir = temp_data_dir();
        let app_id = add_app(&data_dir);
        let ctx = context(&data_dir);
        let path = data_dir.join("apps").join(&app_id).join(DATABASE_FILE);
        let migration = ["CREATE TABLE notes (id INTEGER PRIMARY KEY, body BLOB);".to_owned()];
        let recent = now_millis().to_string();

        tauri::async_runtime::block_on(init(&ctx, &app_id, false, &migration))
            .expect("initial init");
        tauri::async_runtime::block_on(run_queries(
            &ctx,
            &app_id,
            false,
            false,
            vec![QueryInput::Sql(format!(
                "UPDATE {METADATA_TABLE} SET value = '{recent}' WHERE key = '{LAST_COMPACTION_KEY}'"
            ))],
            true,
        ))
        .expect("set recent compaction time");
        tauri::async_runtime::block_on(run_queries(
            &ctx,
            &app_id,
            false,
            false,
            vec![
                QueryInput::Sql("INSERT INTO notes (body) VALUES (zeroblob(1000000))".to_owned()),
                QueryInput::Sql("DELETE FROM notes".to_owned()),
            ],
            true,
        ))
        .expect("insert and delete rows");

        let size_before = std_fs::metadata(&path).expect("database size").len();

        tauri::async_runtime::block_on(init(&ctx, &app_id, false, &migration))
            .expect("init within interval");

        let size_after = std_fs::metadata(&path).expect("database size").len();
        assert_eq!(
            size_after, size_before,
            "a recent compaction should skip another rewrite"
        );

        let results = tauri::async_runtime::block_on(run_queries(
            &ctx,
            &app_id,
            false,
            false,
            vec![QueryInput::Sql(format!(
                "SELECT value FROM {METADATA_TABLE} WHERE key = '{LAST_COMPACTION_KEY}'"
            ))],
            true,
        ))
        .expect("read last compaction");
        assert_eq!(results[0].rows, [vec![Value::String(recent)]]);

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }
}
