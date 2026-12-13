---
name: app-databases
description: Add optional SQLite persistence to a micro app with the runtime database API, including migrations, parameterized queries, and the development tools.
---

# App databases

Micro apps are stateless by default. When an app needs to persist data, use the
runtime's local SQLite database API. It is optional: only load the database
script and call it from apps that need storage.

## Load the script

Load the database script after the host bridge, and only in apps that use it:

```html
<script src="/platform/scripts/bridge.js" defer></script>
<script src="/platform/scripts/database.js" defer></script>
<script src="./app.js" defer></script>
```

The script exposes `window.microappsDatabase` with `initDatabase` and
`runQueries`. Never create or copy `database.js` into the app.

## Initialize with migrations

Call `initDatabase` before any other database call. It runs each migration
string only if it has not run before, so it is safe to call on every start:

```js
const { initDatabase, runQueries } = window.microappsDatabase;

await initDatabase([
  `CREATE TABLE IF NOT EXISTS notes (
     id INTEGER PRIMARY KEY AUTOINCREMENT,
     body TEXT NOT NULL,
     created_at INTEGER NOT NULL
   )`,
]);
```

- Pass an array of SQL strings. Position is the migration id, and one migration
  can contain several statements.
- Migrations are tracked by ordered id and checksum. Never edit, remove,
  reorder, or insert before an already-shipped migration; append new ones.
- If the list diverges from the applied history, for example after a branch
  merge, `initDatabase` fails instead of rerunning or merging migrations.
- Calling `initDatabase` again with more migrations applies only the new ones.
- Do not include `BEGIN` or `COMMIT`; each migration runs in its own
  transaction.
- `runQueries` fails until `initDatabase` has succeeded in this page.

## Run queries

`runQueries(queries, options)` accepts an array of SQL strings or
`{ sql, params }` objects. It returns one result per query, in order:

```js
const [insert] = await runQueries([
  {
    sql: "INSERT INTO notes (body, created_at) VALUES (?, ?)",
    params: [body, Date.now()],
  },
]);

insert.rows_affected; // 1
insert.last_insert_rowid; // new row id

const [result] = await runQueries([
  {
    sql: "SELECT id, body FROM notes ORDER BY id DESC",
    params: [],
  },
]);

result.columns; // ["id", "body"]
result.rows; // [[2, "Second note"], [1, "First note"]]
```

Each result has:

- `columns`: column names; empty when the statement returns no rows.
- `rows`: row values in `columns` order; empty when there are no rows.
- `rows_affected`: rows changed by an INSERT, UPDATE or DELETE.
- `last_insert_rowid`: row id created by the latest INSERT, or `0`.

Always use `?` placeholders and `params` instead of interpolating values into
SQL. Values may be strings, numbers, booleans, `null` or bytes (an array of
numbers, stored as a BLOB). BLOB values come back as arrays of byte numbers.

By default the whole call runs in one transaction: if any statement fails, none
of its changes are committed. Batch related writes into one `runQueries` call.
Do not include `BEGIN` or `COMMIT`. Pass `{ transaction: false }` as the second
argument only for statements that cannot run in a transaction.

## SQL limits

The runtime contains every SQL connection. It allows only the SQL actions and
pragmas an app needs on its own database, so `ATTACH`, `DETACH`, `VACUUM`,
`VACUUM INTO`, extension-loading functions and unsupported pragmas are
rejected. Supported pragmas include `user_version`, `foreign_keys`,
`journal_mode`, `synchronous`, `cache_size`, `table_info` and `index_list`;
`writable_schema`, `trusted_schema`, `schema_version`, `temp_store_directory`
and `hard_heap_limit` are rejected.

One `runQueries` call may contain at most 200 statements. One result may have at
most 25,000 rows, 512 columns, 16 MiB per value and 32 MiB total, and a whole
batch is capped at 64 MiB; add `LIMIT` clauses to large reads. A call is
interrupted after 10 seconds. Migrations are limited to 2,000 entries of max 2 MiB
each and a 60-second run.

## Storage lifecycle

- Each app has one database file, stored outside its source files.
- A live app and its edit session use separate databases. Starting an edit
  session never copies the app database; it gives you a fresh, empty database,
  so development never touches the app's saved data.
- Saving applies the app's new migrations to its existing database on the next
  run; `save_session` never copies session data over saved data. Ending a
  session discards the draft database.
- Deleting the app deletes its database.
- The database is a local file on the user's machine. It is not encrypted or
  shared between apps.

## Development tools

- `run_queries` runs a batch of SQL statements in one transaction by default;
  pass `transaction: false` for statements that cannot run in a transaction.
  It targets the open edit session's database by default.
- The app's live database is separate and protected by a per-app setting.
  `get_settings` reports `database.agent_live_data_access_allowed`, which is off
  by default. While it is off, `run_queries` rejects `live: true`. When the user
  grants access, `live: true` reads and modifies the app's live database, so use
  it carefully.
- To ask for access, call `open_settings` with `section: "database"` and
  `item: "agent-live-data-access"`, then ask the user to enable **Agent access
  to live data**. Retry with `live: true` only after they confirm. Never assume
  access is granted.
- `delete_database` permanently deletes the open edit session's database. It
  cannot delete the app's live database.
- To delete the app's live database, open its settings with `open_settings`
  (`section: "database"`, `item: "delete-database"`) so the user can do it
  themselves. Tell the user to confirm the deletion there; the tool only opens
  the window.

Use these tools to inspect data and verify migrations after editing app code.
The runtime does not expose a database command to app code beyond
`initDatabase` and `runQueries`.

## Rules

- Call `initDatabase` before `runQueries`.
- Keep the full schema in migrations so a new install recreates it.
- Prefer the database API over browser storage; `localStorage`, IndexedDB and
  cookies are unavailable in the sandbox.
- Do not store secrets expecting encryption.
