/** Optional microapps network API; load after bridge.js. */
(function () {
  "use strict";

  function request(method, params) {
    const host = window.__microappsHost;

    if (!host?.isRuntime) {
      return Promise.reject(
        new Error("The microapps network API requires the microapps runtime."),
      );
    }

    return host.request(method, params);
  }

  // Validation

  function normalizeHeaders(headers) {
    if (headers === undefined) {
      return undefined;
    }

    if (!headers || typeof headers !== "object" || Array.isArray(headers)) {
      throw new TypeError("fetch headers must be an object of name/value pairs.");
    }

    const result = {};

    for (const [name, value] of Object.entries(headers)) {
      if (typeof value !== "string") {
        throw new TypeError(`header \`${name}\` must be a string.`);
      }

      result[name] = value;
    }

    return result;
  }

  function normalizeBody(body) {
    if (body === undefined || body === null) {
      return undefined;
    }

    if (typeof body !== "string") {
      throw new TypeError("fetch body must be a string.");
    }

    return body;
  }

  function toResponse(data) {
    const headers = { ...(data.headers ?? {}) };
    const body = typeof data.body === "string" ? data.body : "";

    return Object.freeze({
      url: data.url,
      status: data.status,
      ok: Boolean(data.ok),
      headers: Object.freeze(headers),
      body,
      body_truncated: Boolean(data.body_truncated),
      text: () => Promise.resolve(body),
      json: () => Promise.resolve().then(() => JSON.parse(body)),
    });
  }

  // Public API

  async function fetch(url, options) {
    if (typeof url !== "string" || url.trim() === "") {
      throw new TypeError("fetch(url, options) expects a non-empty URL string.");
    }

    const init = options ?? {};

    if (!init || typeof init !== "object" || Array.isArray(init)) {
      throw new TypeError("fetch(url, options) expects an options object.");
    }

    const result = await request("network.request", {
      url,
      method: init.method,
      headers: normalizeHeaders(init.headers),
      body: normalizeBody(init.body),
    });

    return toResponse(result);
  }

  function normalizeDependencies(dependencies) {
    if (!Array.isArray(dependencies)) {
      throw new TypeError(
        "checkDependencies(dependencies) expects an array of `{ domain, secrets }` objects.",
      );
    }

    return dependencies.map((dependency) => {
      if (
        !dependency ||
        typeof dependency !== "object" ||
        Array.isArray(dependency)
      ) {
        throw new TypeError(
          "dependencies must contain `{ domain, secrets }` objects.",
        );
      }

      const { domain } = dependency;
      const secrets = dependency.secrets ?? [];

      if (typeof domain !== "string" || domain.trim() === "") {
        throw new TypeError("Each dependency needs a non-empty `domain`.");
      }

      if (!Array.isArray(secrets)) {
        throw new TypeError("Each dependency's `secrets` must be an array.");
      }

      for (const name of secrets) {
        if (typeof name !== "string" || name.trim() === "") {
          throw new TypeError(
            "Each dependency's `secrets` must contain non-empty strings.",
          );
        }
      }

      return { domain, secrets };
    });
  }

  async function checkDependencies(dependencies) {
    const params = normalizeDependencies(dependencies);
    const results = await request("network.checkDependencies", params);

    return Array.isArray(results)
      ? results.map((result) => ({
          domain: Boolean(result?.domain),
          secrets: Array.isArray(result?.secrets)
            ? result.secrets.map(Boolean)
            : [],
        }))
      : [];
  }

  window.microappsNetwork = Object.freeze({ fetch, checkDependencies });
})();
