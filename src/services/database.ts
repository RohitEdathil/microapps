import { invoke } from "@tauri-apps/api/core";

/** One statement passed to `runQueries`. */
export type QueryInput = string | { sql: string; params?: unknown[] };

/** Result of one database statement. */
export interface QueryResult {
  columns: string[];
  rows: unknown[][];
  rows_affected: number;
  last_insert_rowid: number;
}

/** Result of applying database migrations. */
export interface MigrationResult {
  applied: number;
  skipped: number;
  total: number;
}

/** Applies migrations that have not run yet. */
export async function initDatabase(
  appId: string,
  session: boolean,
  migrations: string[],
): Promise<MigrationResult> {
  return await invoke<MigrationResult>("init_database", {
    appId,
    session,
    migrations,
  });
}

/** Runs SQL statements against an app's database. */
export async function runQueries(
  appId: string,
  session: boolean,
  queries: QueryInput[],
  transaction = true,
): Promise<QueryResult[]> {
  return await invoke<QueryResult[]>("run_queries", {
    appId,
    session,
    queries,
    transaction,
  });
}

/** Deletes an app's live database; returns whether one existed. */
export async function deleteAppDatabase(appId: string): Promise<boolean> {
  return await invoke<boolean>("delete_app_database", { appId });
}

/**
 * Executes one database request from an app and returns its result.
 *
 * The bridge owns the message protocol; this only validates and dispatches.
 */
export async function executeDatabaseRequest(
  appId: string,
  session: boolean,
  method: string,
  params: unknown,
): Promise<unknown> {
  const values = isRecord(params) ? params : {};

  switch (method) {
    case "init":
      return await initDatabase(
        appId,
        session,
        parseMigrations(values.migrations),
      );
    case "runQueries":
      return await runQueries(
        appId,
        session,
        parseQueries(values.queries),
        parseTransaction(values.transaction),
      );
    default:
      throw new Error(`unknown database method \`${method}\``);
  }
}

function parseMigrations(value: unknown): string[] {
  if (!Array.isArray(value) || !value.every((item) => typeof item === "string")) {
    throw new Error("`migrations` must be an array of SQL strings");
  }

  return value;
}

function parseTransaction(value: unknown): boolean {
  if (value === undefined) {
    return true;
  }

  if (typeof value !== "boolean") {
    throw new Error("`transaction` must be a boolean");
  }

  return value;
}

function parseQueries(value: unknown): QueryInput[] {
  if (!Array.isArray(value)) {
    throw new Error("`queries` must be an array");
  }

  return value.map((query) => {
    if (typeof query === "string") {
      return query;
    }

    if (isRecord(query) && typeof query.sql === "string") {
      if (query.params === undefined) {
        return { sql: query.sql };
      }

      if (!Array.isArray(query.params)) {
        throw new Error("query `params` must be an array");
      }

      return { sql: query.sql, params: query.params };
    }

    throw new Error("each query must be a SQL string or `{ sql, params }`");
  });
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null;
}
