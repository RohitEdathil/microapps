import { invoke } from "@tauri-apps/api/core";

/** Options for one outbound network request. */
export interface NetworkRequestOptions {
  /** Request method, such as `GET` or `POST`. Defaults to `GET`. */
  method?: string;
  /** Request headers as name/value pairs. */
  headers?: Record<string, string>;
  /** Request body as text. */
  body?: string;
}

/** Result of one outbound network request. */
export interface NetworkResponse {
  /** URL after any followed redirects. */
  url: string;
  /** Response status code. */
  status: number;
  /** Whether the status is in the 2xx range. */
  ok: boolean;
  /** Response headers. */
  headers: Record<string, string>;
  /** Response body decoded as text. */
  body: string;
  /** Whether the body exceeded the runtime's size limit. */
  body_truncated: boolean;
}

/** Sends an HTTP request for an app through the runtime. */
export async function requestHttp(
  appId: string,
  url: string,
  options: NetworkRequestOptions = {},
): Promise<NetworkResponse> {
  return await invoke<NetworkResponse>("http_request", {
    appId,
    url,
    method: options.method,
    headers: options.headers,
    body: options.body,
  });
}

/** One domain and the secrets to check for it. */
export interface NetworkDependency {
  /** Host to check against the app's allowed domains. */
  domain: string;
  /** Secret names to check against this domain. */
  secrets?: string[];
}

/** Which of the requested network dependencies are configured. */
export interface NetworkDependencyResult {
  /** Whether the domain is allowed. */
  domain: boolean;
  /** One result per requested secret name, in order. */
  secrets: boolean[];
}

/** Checks an app's network configuration dependencies through the runtime. */
export async function checkNetworkDependencies(
  appId: string,
  dependencies: NetworkDependency[],
): Promise<NetworkDependencyResult[]> {
  return await invoke<NetworkDependencyResult[]>("http_check_dependencies", {
    appId,
    dependencies,
  });
}

/**
 * Executes one network request from an app and returns its result.
 *
 * The bridge owns the message protocol; this only validates and dispatches.
 */
export async function executeHttpRequest(
  appId: string,
  _session: boolean,
  method: string,
  params: unknown,
): Promise<unknown> {
  if (method === "checkDependencies") {
    return await checkNetworkDependencies(appId, parseDependencies(params));
  }

  if (method !== "request") {
    throw new Error(`unknown network method \`${method}\``);
  }

  const values = isRecord(params) ? params : {};

  if (typeof values.url !== "string" || values.url.trim() === "") {
    throw new Error("`url` must be a non-empty string");
  }

  return await requestHttp(appId, values.url, {
    method: parseMethod(values.method),
    headers: parseHeaders(values.headers),
    body: parseBody(values.body),
  });
}

function parseMethod(value: unknown): string | undefined {
  if (value === undefined) {
    return undefined;
  }

  if (typeof value !== "string" || value.trim() === "") {
    throw new Error("`method` must be a non-empty string");
  }

  return value;
}

function parseHeaders(value: unknown): Record<string, string> | undefined {
  if (value === undefined) {
    return undefined;
  }

  if (!isRecord(value)) {
    throw new Error("`headers` must be an object");
  }

  const headers: Record<string, string> = {};

  for (const [name, header] of Object.entries(value)) {
    if (typeof header !== "string") {
      throw new Error(`header \`${name}\` must be a string`);
    }

    headers[name] = header;
  }

  return headers;
}

function parseBody(value: unknown): string | undefined {
  if (value === undefined || value === null) {
    return undefined;
  }

  if (typeof value !== "string") {
    throw new Error("`body` must be a string");
  }

  return value;
}

function parseDependencies(value: unknown): NetworkDependency[] {
  if (!Array.isArray(value)) {
    throw new Error("`dependencies` must be an array");
  }

  return value.map((dependency) => {
    const values = isRecord(dependency) ? dependency : {};

    if (typeof values.domain !== "string" || values.domain.trim() === "") {
      throw new Error("`dependencies[].domain` must be a non-empty string");
    }

    return {
      domain: values.domain,
      secrets:
        values.secrets === undefined
          ? []
          : parseStringList(values.secrets, "dependencies[].secrets"),
    };
  });
}

function parseStringList(value: unknown, label: string): string[] {
  if (!Array.isArray(value)) {
    throw new Error(`\`${label}\` must be an array of strings`);
  }

  return value.map((item) => {
    if (typeof item !== "string" || item.trim() === "") {
      throw new Error(`\`${label}\` must contain non-empty strings`);
    }

    return item;
  });
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}
