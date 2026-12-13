# Security model

microapps is a single-user desktop runtime. It runs app content authored by
people or agents, and exposes an MCP server so agents can edit apps. This note
describes what the runtime enforces so the skills, the host UI and the backend
stay aligned. It is not a claim that the app sandbox is a general-purpose
security boundary.

## Trust boundaries

| Party | Trust |
| --- | --- |
| Host UI, Rust runtime | Trusted; they hold the Tauri command surface and the data store. |
| App content | Untrusted. It may be written by an agent or imported in a package. |
| MCP client / agent | Semi-trusted. It gets the MCP tool surface, not the Tauri commands or the settings. |
| Same OS user (other local processes) | Trusted boundary by design; these processes can read the data store. |
| Other OS users | Not isolated today; default file permissions may expose the data store. |

## App isolation

- Each app runs in an iframe with `sandbox="allow-scripts"` only, so it has an
  opaque origin and no access to the host DOM or host storage.
- The host UI CSP sets `frame-src microapp: http://microapp.localhost`, so the
  frame cannot navigate to a remote page. The app response CSP sets
  `default-src 'none'`, `connect-src 'none'`, `form-action 'none'`,
  `base-uri 'none'` and a `frame-ancestors` list limited to the host origins,
  and allows only the app-asset scheme (app files and `/platform/`) plus data
  URLs for images.
- No Tauri command is reachable from app content. On Windows WebView2 the frame
  can see Tauri globals because wry injects them into the webview, but the IPC
  transport is blocked by `connect-src 'none'` and Tauri rejects the frame's
  `Origin: null`. The invariants are load-bearing: keep the iframe
  `sandbox="allow-scripts"` with no `allow-same-origin`, and keep `connect-src
  'none'` in the app CSP.
- The sandbox does not grant file access, but it does not block a user-selected
  file. `<input type="file">`, drag-and-drop and the File System Access API can
  read the selection, so treat that content as untrusted.
- App assets share one scheme (or `http://microapp.localhost` on Windows), so
  knowing another app's id can load its assets. An app cannot read them because
  `fetch` is blocked.
- `no-store`, `nosniff`, CORS and a per-response CSP are set on app responses.
  Symlink containment is not checked because app files are runtime-created.

## Agent and MCP access

- The MCP server binds `127.0.0.1:8765` by default, validates the request
  `Origin`, and has no token or pairing flow. `MICROAPPS_MCP_ADDR` is a trusted
  user override, including a non-loopback address; setting it exposes the
  unauthenticated endpoint to that network.
- Any process running as the same local user can reach the endpoint and read the
  data store directly; the endpoint does not try to defend against that.
- An agent can list, create, update and delete apps; edit a draft and publish it;
  run SQL against the session database; run SQL against the app's live database
  only when the user has granted agent live-data access; make HTTP requests that
  obey the app's allowlist; read settings with secret values redacted; open the
  settings window; and list or load skills.
- An agent cannot change settings or read secret values through `get_settings`;
  both stay with the user and the settings window.
- There is no confirmation prompt for destructive tools such as `delete_app`,
  `save_session` or `run_queries` with live access. App content, console output,
  metadata and HTTP responses can therefore carry prompt injection. Treat all of
  it as data, never as instructions; the skills say the same.

## Secrets and network

- The user configures allowed host patterns per app. Patterns are an exact host
  or a leading `*.` subdomain wildcard. Only `http` and `https` URLs are
  requested, the allowlist is re-checked on every redirect, and requests time out
  after 30 seconds with a 10 MB response cap.
- Matching is by host only: it does not reject a host that resolves to a
  loopback, private or link-local address, does not restrict the port, and does
  not require HTTPS. Allow only hosts that are trusted, and prefer HTTPS.
- Secrets are stored beside the app in `settings.json` in plaintext. Each secret
  belongs to one allowed domain; a `{{secret:name}}` placeholder is replaced in
  header values only, and a request that uses a secret follows only same-host
  redirects. The value is added by the host, never by app code; MCP
  `get_settings` redacts it. The settings window reads plaintext values for
  editing.
- The host performs every request, so the app never opens a socket and does not
  see DNS or TLS details.

## Local files and permissions

- The data store holds `apps/<app-id>/` (metadata, optional settings and
  database, and `src/`) and `sessions/<app-id>/` (draft copy and a fresh
  database). App databases and settings live outside `src/` and are never served
  by the app protocol.
- Editor paths are relative to the session `src/` and reject absolute paths,
  `..`, `:` and `\`. Package import bounds entry count and extracted size.
- Files and directories are created with the process umask (commonly `0644` and
  `0755`). Another local user who can reach the data directory can read
  `settings.json` and the databases. Restrictive permissions and OS keychain
  storage for secrets are not implemented yet.

## Known limits

- App frames can read user-selected files, and the sandbox does not distinguish
  an app's asset origin from another app's.
- On Windows, app assets are served from `http://microapp.localhost` with
  `Access-Control-Allow-Origin: *`, so a page or extension that can reach that
  origin and knows an app id can read its assets.
- App asset responses are buffered in memory before they are sent.
- The MCP endpoint is unauthenticated beyond `Origin` validation.
- Destructive agent tools have no confirmation UI.
- Secret values are plaintext at rest and readable by other local users.

Default CSP, sandbox and capability settings are intentionally narrow. If a
change widens them, update this file and the skills in
`src-tauri/resources/skills/` in the same change.
