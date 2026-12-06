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

/** Checks hosts against an app's allowed domains through the runtime. */
export async function areDomainsAllowed(
  appId: string,
  domains: string[],
): Promise<boolean[]> {
  return await invoke<boolean[]>("http_domains_allowed", { appId, domains });
}

/**
 * Executes one HTTP request from an app and returns its result.
 *
 * The bridge owns the message protocol; this only validates and dispatches.
 */
export async function executeHttpRequest(
  appId: string,
  _session: boolean,
  method: string,
  params: unknown,
): Promise<unknown> {
  if (method === "domainsAllowed") {
    const values = isRecord(params) ? params : {};
    return await areDomainsAllowed(appId, parseDomains(values.domains));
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

function parseDomains(value: unknown): string[] {
  if (!Array.isArray(value)) {
    throw new Error("`domains` must be an array of strings");
  }

  return value.map((domain) => {
    if (typeof domain !== "string" || domain.trim() === "") {
      throw new Error("`domains` must contain non-empty strings");
    }

    return domain;
  });
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}
