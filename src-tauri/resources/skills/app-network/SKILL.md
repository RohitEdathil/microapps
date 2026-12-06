---
name: app-network
description: Make outbound network requests from a micro app through the runtime's domain-allowlisted fetch wrapper, and use the matching MCP tool during development.
---

# App network requests

Micro apps run in a sandbox with no direct network access. When an app needs to
call a remote API, use the runtime's optional network wrapper. The host performs
the request, so the app sandbox and CSP stay locked down.

The user controls which hosts are allowed. Requests to any other host fail.

## Load the script

Load the network script after the host bridge, and only in apps that need it:

```html
<script src="/platform/scripts/bridge.js" defer></script>
<script src="/platform/scripts/network.js" defer></script>
<script src="./app.js" defer></script>
```

The script exposes `window.microappsNetwork` with `fetch` and
`areDomainsAllowed`. Never create or copy `network.js` into the app.

## Fetch

`window.microappsNetwork.fetch(url, options)` accepts an absolute `http` or
`https` URL and returns a fetch-like response:

```js
const response = await window.microappsNetwork.fetch(
  "https://api.example.com/notes",
  {
    method: "POST",
    headers: {
      "content-type": "application/json",
      authorization: `Bearer ${token}`,
    },
    body: JSON.stringify({ body: "First note" }),
  },
);

response.ok; // true for 2xx
response.status; // 200
response.url; // final URL after redirects
response.headers["content-type"];

const note = await response.json();
// or: const text = await response.text();
```

- `method` defaults to `GET`.
- `headers` is a plain object of string values.
- `body` must be a string. Serialize JSON yourself and set `content-type`.
- The response has `body` as text plus `text()` and `json()` helpers, `status`,
  `ok`, `url`, `headers`, and `body_truncated`.
- Requests time out after 30 seconds. Responses are limited to 10 MB; check
  `body_truncated` when the body may be large.
- Redirects are followed only while the next host is also allowed.

The response is entirely buffered, so there is no streaming API. Parse or page
large results in the API design where possible.

## Check allowed domains at startup

The runtime enforces the allowlist on every request. Apps can also ask the
runtime whether their hosts are allowed, so they can show a clear message before
attempting a request. The runtime resolves exact hosts and `*` wildcards, so the
app never has to implement matching:

```js
const url = "https://api.example.com/notes";
const host = new URL(url).hostname;

const [ready] = await window.microappsNetwork.areDomainsAllowed([host]);

if (!ready) {
  showConfigurationMessage();
}
```

`areDomainsAllowed(domains)` takes an array of host strings and returns an array
of booleans in the same order. Exact hosts match only that host; `*.example.com`
matches subdomains at any depth, such as `api.example.com`, but not
`example.com`. Only a leading `*.` is a wildcard; any other `*` placement does
not match. Check several hosts in one call when the app talks to more than one
API.

This startup check is only a suggestion. Always handle a rejected request too,
because the list can change while the app is open.

## Asks for access

Agents cannot change app settings. If a request fails because the host is not
allowed, call `open_settings` with `section: "network"` and item `"allowed-domains"`,
then ask the user to add the host. Retry only after they confirm.

The agent can make the same requests during development with the
`http_request` tool, which also obeys the app's allowlist:

```json
{
  "app_id": "microapp:<uuid>",
  "url": "https://api.example.com/notes",
  "method": "GET",
  "headers": { "accept": "application/json" }
}
```

Use `http_request` to verify the API, response shape and authentication, but
do not print or persist secrets in app files or logs.

## Rules

- Only `http` and `https` URLs are allowed.
- The host must match an allowed domain, including after redirects. Patterns are
  exact hosts or a leading `*.` subdomain wildcard.
- Do not use `fetch`, `XMLHttpRequest` or WebSockets directly; the sandbox
  blocks them. Use `window.microappsNetwork.fetch`.
- Keep API base URLs configurable or documented so the user knows which hosts
  the app needs.
- Never embed long-lived secrets in app source. Prefer asking the user to paste
  a token at runtime if the app needs one.
- The runtime does not cache responses or store cookies for the app. Send every
  required header explicitly.
