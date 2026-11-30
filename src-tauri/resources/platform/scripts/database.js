/** Optional microapps database API; load after bridge.js. */
(function () {
  "use strict";

  let initialized = false;

  function request(method, params) {
    const host = window.__microappsHost;

    if (!host?.isRuntime) {
      return Promise.reject(
        new Error("The microapps database API requires the microapps runtime."),
      );
    }

    return host.request(method, params);
  }

  // Validation

  function validateMigrations(migrations) {
    if (
      !Array.isArray(migrations) ||
      !migrations.every((migration) => typeof migration === "string")
    ) {
      throw new TypeError(
        "initDatabase(migrations) expects an array of SQL strings.",
      );
    }
  }

  function normalizeQueries(queries) {
    if (!Array.isArray(queries)) {
      throw new TypeError("runQueries(queries) expects an array.");
    }

    return queries.map((query) => {
      if (typeof query === "string") {
        return query;
      }

      if (
        query &&
        typeof query === "object" &&
        typeof query.sql === "string"
      ) {
        if (query.params !== undefined && !Array.isArray(query.params)) {
          throw new TypeError("query.params must be an array.");
        }

        return query.params === undefined
          ? { sql: query.sql }
          : { sql: query.sql, params: query.params };
      }

      throw new TypeError(
        "Each query must be a SQL string or an object with a `sql` string.",
      );
    });
  }

  // Public API

  async function initDatabase(migrations) {
    validateMigrations(migrations);

    const result = await request("database.init", { migrations });
    initialized = true;

    return result;
  }

  async function runQueries(queries, options) {
    if (!initialized) {
      throw new Error("Call initDatabase() before runQueries().");
    }

    return await request("database.runQueries", {
      queries: normalizeQueries(queries),
      transaction: parseTransaction(options),
    });
  }

  function parseTransaction(options) {
    if (options === undefined) {
      return true;
    }

    if (!options || typeof options !== "object") {
      throw new TypeError("runQueries(queries, options) expects an object.");
    }

    if (options.transaction === undefined) {
      return true;
    }

    if (typeof options.transaction !== "boolean") {
      throw new TypeError("options.transaction must be a boolean.");
    }

    return options.transaction;
  }

  window.microappsDatabase = Object.freeze({ initDatabase, runQueries });
})();
