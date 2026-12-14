# AGENTS.md

Guidance for coding agents working in this repository.

## Project

`microapps` is a Tauri 2 desktop runtime for self-contained apps. Each app is a
directory in the data store with a `metadata.json` and app files directly
under `src`. The host UI lists apps and mounts an app's source in a sandboxed
iframe served by a custom protocol.

- Host UI: React 19 + TypeScript + Vite (`src/`)
- Runtime: Rust 2024 + Tauri 2 (`src-tauri/src/`)
- Package manager: pnpm

`docs/SECURITY.md` records the local trust model: the app sandbox, MCP agent
access, secret scope and file permissions. Keep it and the bundled skills
aligned with the enforced behavior when either changes.

## Commands

| Task | Command |
| --- | --- |
| Type-check + build host UI | `pnpm build` |
| Rust check | `cargo check` (in `src-tauri/`) |
| Rust tests | `cargo test` (in `src-tauri/`) |
| Format Rust | `cargo fmt` (in `src-tauri/`) |
| Run the app | `pnpm tauri dev` |
| Release build | `pnpm tauri build` |
| Tagged release | Push a `v*` tag; `.github/workflows/release.yml` builds installers and publishes a GitHub Release |

There is no host UI linter or test runner configured. `pnpm build` runs `tsc`
and Vite, so it is the type-check and build gate. Keep `cargo fmt` clean and
make sure `cargo test` passes after Rust changes.

`pnpm dev` starts Vite alone; `pnpm tauri dev` starts Vite through Tauri's
`beforeDevCommand` and opens the desktop window.

## Layout

```
src/
├── main.tsx              React entry point
├── App.tsx               Router host + not-found fallback
├── router.ts             Hash routing, route table, query-param props
├── components/           Shared host UI components
│   ├── Button/           Button variants + ref forwarding
│   ├── Dialog/           Modal dialog and action contract
│   ├── ErrorState/       Card and page error alerts
│   ├── Popover/          Controlled anchored popover
│   ├── Switch/           Accessible on/off switch
│   └── Toast/            Toast provider and notification view
├── icons/                Shared SVG icon components
├── pages/
│   ├── ListPage/         App grid and create/delete flows
│   │   └── components/   AppCardMenu, CreateAppDialog, DeleteAppDialog
│   ├── AppPage/          Sandboxed app iframe
│   └── SettingsPage/     App settings window (section switcher)
└── services/
    ├── apps.ts           Typed wrappers around app Tauri commands
    ├── core.ts           Typed wrappers around runtime Tauri commands
    ├── settings.ts       App settings wrappers and useAppSettings hook
    ├── bridge.ts         Host side of the app postMessage bridge
    ├── network.ts        Outbound network request wrappers and bridge handler
    ├── packages.ts       App package import/export wrappers
    └── ui_events.ts      UI control event hook

src-tauri/
├── resources/        Bundled runtime resources
│   ├── skills/       Agent skills served over MCP
│   ├── base_app/     Template copied into new apps
│   └── platform/     Runtime assets served to every app under /platform
└── src/
    ├── lib.rs        Builder, plugins, protocol registration, setup
    ├── handlers/
    │   ├── commands.rs  Tauri command handlers
    │   └── mcp.rs    MCP tools calling the service functions
    ├── core/
    │   ├── context.rs  Context: shared state (paths, MCP endpoint, UI)
    │   ├── file_server.rs  microapp:// protocol (app + platform assets, CSP)
    │   ├── fs.rs      Shared filesystem helpers
    │   ├── mcp_server.rs  In-process MCP streamable HTTP server
    │   ├── store.rs   Data store directory initialization
    │   └── ui_controller.rs  Host UI refresh events
    ├── services/
    │   ├── apps.rs   app lifecycle functions: list/create/update/delete/load
    │   ├── console.rs  bounded per-app console buffers
    │   ├── database.rs optional per-app SQLite databases, database settings and agent live-data enforcement
    │   ├── network.rs   outbound network requests, domain allowlist and network settings
    │   ├── package.rs   app import/export as .mapp zip packages
    │   ├── settings.rs per-app settings stored in settings.json
    │   ├── editor.rs draft-session functions: read/write/grep/save
    │   └── skills.rs bundled skill catalog and list/load helpers
```

`core/fs.rs` holds the filesystem primitives the service modules share — `is_dir`,
`is_file`, `copy_dir_all`, `copy_file`, `replace_file`,
`remove_file_if_present` and `replace_dir` (staged, rename-based directory
swap). Add new generic file helpers there instead of duplicating them in a
service.

Data store layout:

```
<data-dir>/apps/<app-id>/
├── metadata.json
├── settings.json    optional app settings
├── database.sqlite  optional app database
└── src/
    ├── index.html
    ├── app.js
    └── styles.css

<data-dir>/sessions/<app-id>/
├── database.sqlite  fresh database for the session
└── src/            copy of an open session's draft
```

In development `.cargo/config.toml` sets `MICROAPPS_DATA_DIR=.microapps` (repo
root). `.microapps` is gitignored and contains sample apps; edits there are
local data, not source changes.

## Architecture

### Host UI and routing

- `App.tsx` is intentionally minimal: it calls `useRouter().getPage()` and
  renders the result, with the not-found markup kept locally.
- Routing is hash-based in `src/router.ts`: `#/list`, `#/app?appId=<id>`,
  `#/session?appId=<id>` and
  `#/settings?appId=<id>[&section=<section>][&item=<item>]`. The route table
  maps paths to components, and query parameters become page props.
- `PageProps` is `Record<string, string>`. Page components accept only string
  props and parse/validate anything else themselves.
- `router.ts` must stay a `.ts` file. It uses `createElement(Page, props)`
  rather than JSX.

### App settings windows

- `SettingsPage` is served at `#/settings?...` in one window per app, opened
  by `core::windows::open_settings`. The card menu and the
  `open_settings_window` command open it; the `open_settings` MCP tool opens it
  for agents.
- Settings sections are sidebar entries. `general` has the name and description
  controls (`name`, `description` items); `database` has
  `agent-live-data-access` and `delete-database`; `network` has `allowed-domains`.
  The `section` and `item` props select and highlight them.
- Each section is wrapped in `SettingsHighlightProvider` and renders its items
  with `SettingsItem`. The provider scrolls the item with the matching id into
  view and focuses it, and `SettingsItem` adds the shared
  `settings-highlighted` class, so sections never manage highlight refs or
  effects themselves.
- Opening settings while its window is already open navigates it to the new
  hash route instead of rebuilding the window. Each route carries a unique
  `t` parameter, so the window always retargets even when the requested
  section and item match a stale fragment.
- The settings page deletes the app's live database through
  `delete_app_database`. Session databases remain tied to the edit session.

### Change notifications

- `core/ui_controller.rs` provides `UiController`, which emits
  `microapps:ui-control` events shaped as `{ type, payload: { appId? } }`.
  `refresh_list_page()` reloads the app list, `refresh_app(app_id)` reloads one
  app page, and `refresh_session` / `session_saved` target the edit window.
- `UiController` is held as a field on `Context`, passed to `Context::new`, and
  reached with `context.ui()`; it is not managed separately. `Context::init`
  constructs it with `UiController::new(app.handle().clone())`, while tests use
  `UiController::default()` as a no-op.
- Only the MCP tools call the refresh methods after successful mutations. Tauri
  commands are initiated by the host UI, which already refreshes itself.
- `src/services/ui_events.ts` exports `useBindControlEvent`, which binds
  `refreshListPage` and `refreshApp(appId)` callbacks for a component's
  lifetime. `ListPage` reloads its list; `AppPage` reloads the matching app.

### Host UI components

- Shared components live under `src/components/<Name>/` with a default export,
  an `index.ts` barrel, and a co-located CSS file. Page-specific components
  live under `src/pages/<Page>/components/`.
- Use `Button` for host UI buttons instead of raw `<button>`. It defaults to
  `type="button"` and supports `primary`, `secondary` (default) and `danger`
  variants.
- Use `Dialog` for modals. Its contract is `open`, `title`, `content`,
  `primaryAction` (`{ text, callback }`), optional `isDestructive`, optional
  `secondaryAction` (Cancel by default) and `onClose`. Async action callbacks
  are awaited, and dialog actions are disabled while one runs.
- Use `Popover` for anchored panels and menus. It is controlled with `open`
  and `onOpenChange`, takes a trigger render prop and handles outside clicks,
  focus loss and Escape.
- Use `ErrorState` for error messages. It takes `message`, optional `title` and
  `action`, and a `variant`: `card` for pages, sections and dialogs, and `page`
  for full-window content.
- Use `Switch` for boolean settings and toggles. It is controlled with
  `checked` and `onCheckedChange` and renders an accessible `role="switch"`.
- Use `ToastProvider` (mounted in `main.tsx`) and `useToast()` for transient
  status and error notifications. `showToast(message, { kind, duration })`
  auto-dismisses after a per-kind delay; `kind: "error"` uses the alert role.
- Icons live in `src/icons` as components accepting `SVGProps<SVGSVGElement>`
  and are exported from `src/icons/index.ts`. Add new icons there instead of
  inlining `<svg>` in pages.
- `public/microapps.svg` is the app mark and the single source for the favicon
  and bundle icons. Keep its transparent padding: the tile matches the macOS
  icon grid (824 of 1024 px), so it renders the same size as other dock icons.
  After changing it, regenerate the Tauri icon set with
  `pnpm tauri icon public/microapps.svg -o src-tauri/icons`.

### Rust backend

- `lib.rs` registers the async `microapp://` protocol and manages `Context`
  state in `setup`.
- `core/context.rs` defines `Context`, the sole state holder. `Context::init`
  resolves the data directory (`MICROAPPS_DATA_DIR`, else the platform app data
  directory), the bundled base app template and the skill catalog, then builds
  the `UiController`. `Context` holds the apps, sessions and base-app
  directories, the published MCP endpoint URL and a `UiController`; it is the
  only value registered with Tauri and is passed by reference to every function
  in `apps.rs` and `editor.rs`. Add new shared paths or state here.
- `apps.rs` and `editor.rs` contain free `async` functions that take
  `ctx: &Context` as their first argument; they do not own state or methods.
- `apps::ensure_valid_app_id` and `apps::ensure_app_exists` centralize app id
  validation and the app-directory existence check. Reuse them in services
  instead of repeating the validation and not-found errors.
- All commands live in `handlers/commands.rs` and must be added to the
  `generate_handler!` list in `handler()`.
- Commands and service functions are `async`; file I/O uses `tokio::fs`.
  Convert `io::Error` to `String` only at the command boundary.
- `apps::get_app_url` validates that the app's `index.html` exists and returns
  the protocol URL. `load_app` returns `LoadedApp { app, source_url }`.

### Draft editing sessions

- `services/editor.rs` provides draft-session functions over `Context`, with
  one draft session per app. `start_session` copies the app's `src/` to
  `<data-dir>/sessions/<app-id>/src/`; `read_file`, `write_file`, `edit_file`,
  `grep`, `create_dir` and `list_dir` edit that copy; `save` replaces the
  app's `src/` with it; `end_session` deletes it.
- A session has no id of its own: it is identified by the app id, which is why
  an app can never have two. `Session` carries `app_id` and `source_url`, and
  the protocol serves drafts from `/editsession/<app-id>/<file>`, mirroring
  `/platform/<file>` under `SESSION_SEGMENT`.
- Editor paths are relative to the session's `src/`. `relative_path` rejects
  absolute paths, `..`, `:`, `\` and control characters so an agent-supplied
  path can never escape the session.
- `save` copies the draft next to the app's `src/`, then swaps with two renames
  and restores the previous directory if the swap fails. It leaves the session
  open and does not emit UI events; the MCP tool refreshes the list and the
  app.
- Deleting an app deletes its session directory too, so a draft is never left
  behind: `apps::delete` calls `editor::end_session` with the same context.

### App databases

- `services/database.rs` owns an optional SQLite database per app. The file is
  `<data-dir>/apps/<app-id>/database.sqlite`, outside `src/`, so the protocol
  never serves it. `rusqlite` is used through `spawn_blocking`.
- `init` records each migration's ordered id and checksum in
  `_microapps_migrations`, runs only new ones, and rejects modified, removed or
  reordered histories. `run_queries` executes parameterized statements in one
  transaction by default and returns `columns`, `rows`, `rows_affected` and
  `last_insert_rowid` per statement.
- Every connection installs a SQLite authorizer and deadline. It allows only
  the actions and pragmas an app needs on its own database, so `ATTACH`,
  `DETACH`, `VACUUM` and filesystem- or schema-writing pragmas are denied, and
  caps statement count, rows, value size and result size.
- An edit session uses `<data-dir>/sessions/<app-id>/database.sqlite`, a fresh
  database created when the session starts. `editor::save` never copies it over
  the app's database: the app applies new migrations to its own database when
  it next runs, and ending the session discards the draft database.
- `resources/platform/scripts/database.js` is optional and exposes
  `window.microappsDatabase`. It sends `database.*` requests through the
  bridge's generic request channel; `src/services/bridge.ts` dispatches them
  through `src/services/database.ts` to the `init_database` and `run_queries`
  commands. `AppView` marks session frames with `editSession` so they target
  the session database.
- The `run_queries` MCP tool delegates to `database::run_queries` with
  `is_from_agent: true`, which runs a batch in one transaction by default and
  can target the app's live database with `live: true` only when the user has
  granted agent access. The `delete_database` MCP tool only deletes the session
  database; the app's live database must be deleted by the user through settings.
- `database::DatabaseSettings` is the app settings `database` scope. The
  settings window's `database` section edits
  `database.agent_live_data_access_allowed` through the `get_app_settings` and
  `put_app_settings` commands, at item `agent-live-data-access`.
- The settings window's `database` section deletes the app's live database with
  `delete_app_database`, then refreshes open app windows.

### App network requests

- `services/network.rs` owns outbound requests for apps and agents. The host
  performs each request with `reqwest`, so the sandboxed iframe never needs
  network access and the CSP keeps `connect-src 'none'`.
- `network::NetworkSettings` is the app settings `network` scope. Its `domains`
  list holds `NetworkDomain` entries that combine an allowed pattern with the
  secrets sent to it. A pattern is an exact host such as `api.example.com` or a
  leading-`*.` subdomain pattern such as `*.example.com`, which matches
  subdomains at any depth but not the bare host. Entries must be bare hosts,
  without a scheme, path or port. Requested hosts are canonicalized with the
  `url` crate, so case, trailing dots and IDNs do not affect matching. An empty
  list blocks every request. Patterns are validated when settings are written,
  so invalid entries are rejected instead of being ignored at request time. The
  settings window's `network` section edits the list at item `allowed-domains`.
- Each `NetworkDomain::secrets` holds user-configured `NetworkSecret` values,
  which are therefore only sent to that domain. Apps reference one with a
  `{{secret:name}}` placeholder in a request header value; `network::request`
  replaces every placeholder before sending. Missing secrets and hosts that do
  not match the owning domain fail with `PermissionDenied`. Secret names stay
  globally unique and values are validated when settings are written.
  Placeholder resolution is header-only, and a request that uses secrets only
  follows same-host redirects so a value cannot leak to another host. The
  settings window's `network` section edits a domain's secrets in the same
  add/edit dialog as the domain, at item `allowed-domains`.
- The allowlist applies to the initial URL and to every redirect. Only `http`
  and `https` URLs are allowed. Responses are capped at 10 MB and requests time
  out after 30 seconds.
- `resources/platform/scripts/network.js` is optional and exposes
  `window.microappsNetwork` with `fetch(url, options)` and
  `checkDependencies(dependencies)`. It sends `network.*` requests through the
  bridge; `src/services/bridge.ts` dispatches them through
  `src/services/network.ts` to the `http_request` and
  `http_check_dependencies` commands. `checkDependencies()` takes an array of
  `{ domain, secrets }` entries and returns per-domain results, so apps can
  validate their network configuration at startup without implementing wildcard
  matching.
- The `http_request` MCP tool calls the same service and allowlist, so agents
  cannot bypass the user's domains or leak secrets. The `get_settings` MCP tool
  redacts secret values. There is no MCP tool that changes settings; use
  `open_settings` at section `network`, item `allowed-domains`.
- `app-network` documents the platform script, response shape, secrets and
  startup dependency checks for agents.

### App settings

- `services/settings.rs` owns optional per-app settings in
  `<data-dir>/apps/<app-id>/settings.json`, outside `src/`. `get` defaults every
  absent field and returns defaults when the file is missing; `put` replaces the
  file. `AppSettings` groups settings by area, and each area's type is owned by
  the service that uses it.
- `src/services/settings.ts` exports `useAppSettings`, which loads an app's
  settings and writes optimistic updates that roll back on failure. Settings
  sections use it instead of calling `get_app_settings` / `put_app_settings`.
- `settings::get` takes a `show_secrets` flag and clears secret values unless it
  is set. The `get_settings` MCP tool reads with secrets hidden; the
  `get_app_settings` command reads them for the host UI. There is no MCP tool
  that changes settings; only the user changes them through the settings window.

### App packages

- `services/package.rs` exports an app as a `.mapp` zip with `metadata.json`,
  `src/`, and optionally `database.sqlite` and `settings.json`. Settings are
  redacted through `settings::get` unless secrets are included.
- Import copies the selected file into the OS temp directory, requires a valid
  `metadata.json` and `src/index.html`, then installs the package as a new app
  with a fresh id and a cleared `last_viewed_at`. The original file is left in
  place. Extraction is bounded by an entry count and a total uncompressed size
  limit so a package cannot expand without bound.
- The `export_app` and `import_app` commands back the list page menus; the
  host uses `tauri-plugin-dialog` for open and save pickers.

### Console capture

- `resources/platform/scripts/bridge.js` wraps `console` and reports events to
  the host as `microapps:console`; it also reports uncaught errors and
  unhandled rejections.
- `src/services/console.ts` validates and batches those messages. The bridge
  owns a `ConsoleReporter` only in edit mode, which `SessionPage` enables via
  `AppView`'s `editSession` prop; live app windows never feed the buffer.
- `services/console.rs` keeps a bounded per-app buffer on `Context`. It is cleared
  when a session starts or ends and when an app is deleted.
- The `read_console` MCP tool reads events newer than a Unix millisecond
  timestamp and reports the buffer's oldest and newest timestamps. Capture
  depends on the app loading the platform bridge.

### In-process MCP server

- `core/mcp_server.rs` starts a streamable HTTP MCP server on Tauri's async
  runtime during `setup`, so MCP clients share the desktop app's process and
  data store. It binds to `127.0.0.1:8765` by default; override the address with
  `MICROAPPS_MCP_ADDR`. The endpoint is `/mcp`, for example
  `http://127.0.0.1:8765/mcp`.
- The server binds `127.0.0.1` by default. `MICROAPPS_MCP_ADDR` is an explicit
  user override and is trusted as-is, so setting it to a non-loopback address
  exposes the unauthenticated server; only do that deliberately. Origin
  validation is enabled. Do not relax these defaults without being asked.
- Tools live in `handlers/mcp.rs` and cover the app lifecycle: `list_apps`,
  `create_app`, `update_app` and `delete_app`, the draft session lifecycle:
  `start_session`, `read_file`, `edit_file`, `grep`, `write_file`,
  `create_dir`, `list_dir`, `save_session` and `end_session`, the database
  helpers `run_queries` and `delete_database`, the HTTP helper `http_request`,
  the settings helpers `get_settings` and `open_settings`, and the skill helpers
  `list_skills` and `load_skill`. Add
  new lifecycle operations to both the service functions and
  `handlers/mcp.rs` so the surfaces stay in sync, and call the `context.ui()`
  refresh methods so open windows refresh. `apps::load`, `get_app_url` and
  `source_dir` remain internal helpers.
- `MicroappsServer` and its tool handlers live in `handlers/mcp.rs`;
  `core/mcp_server.rs` holds the `ServerHandler` impl, which declares
  capabilities, server instructions and the native skills/resources methods.
  Its tool router is `pub(crate)` so the handler impl can reach it.
- The MCP handler holds an `AppHandle` and resolves the context with
  `try_state::<Context>()`, matching command DI. Manage `Context` before
  spawning the MCP server in `setup`.
- `Context::mcp_endpoint` publishes the actual bound URL (including a custom
  `MICROAPPS_MCP_ADDR` or an OS-assigned port) and clears it when the server
  stops. The `get_mcp_endpoint` command exposes it to the host UI, whose Connect
  popup reads it instead of hardcoding the default address.
- `App`, `LoadedApp` and `AppSortColumn` derive `JsonSchema` from rmcp's
  `schemars` re-export so tool inputs and structured outputs are generated from
  the service types. Use `rmcp::schemars` rather than adding a direct `schemars`
  dependency, and keep those derives when changing the types.
- Binding failures are logged and do not abort app startup, so a port conflict
  only disables MCP.

### App source protocol and sandboxing

- `core/file_server.rs` serves `/<app-id>/<rest>` from
  `<data-dir>/apps/<app-id>/src`. It extracts the app id, validates it
  via `apps::source_dir`, rewrites the URI to `/<rest>`, and delegates
  to `tower_http::services::ServeDir`.
- `core/file_server.rs` also serves `/<platform-segment>/<rest>` from
  `resources/platform`. That route is shared by every app and holds
  runtime-owned assets such as `scripts/bridge.js`, `scripts/database.js` and
  `scripts/network.js`.
  Apps reference them with root-relative URLs; keep platform assets out of app
  `src/` directories.
- `ServeDir` handles traversal rejection, `index.html`, MIME types, ranges and
  conditional requests. Symlink containment is deliberately not checked:
  app files are created by the runtime. Do not reintroduce canonicalization
  unless the user asks.
- Every response gets `no-store`, CORS, `nosniff`, and the CSP from `app_csp`.
  The CSP lists the `microapp:` scheme explicitly because the sandboxed iframe
  has an opaque origin, and limits `frame-ancestors` to the host window origins
  rather than `'none'` because the host must embed the app.
- The host UI sets its own CSP: `frame-src` allows only the app schemes
  (`microapp:` and `http://microapp.localhost`), so an app frame cannot navigate
  off-origin. The production policy lives in `tauri.conf.json`; `index.html`
  carries the dev-compatible policy because Tauri desktop dev loads the Vite
  page directly. Keep both in sync when adding a host asset or origin.
- Tauri capabilities are split by window role under `src-tauri/capabilities/`:
  `default` (`main`) owns the file dialog, `app` and `session` windows get only
  event listening and window close, and `settings` windows get no plugin
  permissions. Keep app/session capabilities narrow; app content runs in a
  sandboxed frame.
- `AppPage.tsx` uses `sandbox="allow-scripts"` only. Do not add
  `allow-same-origin`, host permissions, or relax the CSP.
- The bridge is a `postMessage` handshake: `microapps:ready` from the app and
  `microapps:init` with the app metadata in reply. Platform capabilities call
  the host with `microapps:request` (`<namespace>.<method>`) and receive
  `microapps:response` or `microapps:error`; handlers are keyed by namespace in
  `src/services/bridge.ts`. It lives in `src/services/bridge.ts`; `AppPage.tsx`
  only wires the iframe and app metadata to it. Incoming messages are trusted
  only when `event.source === iframe.contentWindow`.

### Runtime resources

- Runtime-provided files live in `src-tauri/resources` and are bundled with
  `bundle.resources` as `resources/**/*`. Resolve them with
  `app.path().resolve(..., BaseDirectory::Resource)`. In development Tauri
  copies them to `target/<profile>/resources`.
- `base_app` is the template copied into `<data-dir>/apps/<app-id>` when an app
  is created. It contains `metadata.json` and the `src/` skeleton, without a
  banner.
- `platform` holds runtime-owned assets shared by every app, such as
  `scripts/bridge.js`, `scripts/database.js`, `scripts/network.js` and
  `svg/default_banner.svg`. They
  are served by `core/file_server.rs` under `/platform/`, so they never live
  alongside agent-generated app code. Keep the bridge in sync with the host
  bridge in `src/services/bridge.ts`. The default banner is used when an app
  has no `src/banner.svg`.
- `skills` holds Agent Skills served over MCP. Each skill is a directory with a
  `SKILL.md` carrying `name` and `description` frontmatter; nested skill
  directories are supported. `services/skills.rs` loads the tree with rmcp's
  `SkillCatalog` into a `SkillStore` on `Context`, and the MCP server serves it
  through `skills/list`, `skills/get`, `resources/list`, `resources/read` and
  `resources/directory/read`. The `list_skills` and `load_skill` tools expose
  the same content to clients without native skill support. `building-micro-apps`
  is the main workflow; `app-databases` documents the optional database API and
  `app-network` documents the optional outbound network API.
- The skills are the runtime's instructions for agents, so update the relevant
  `SKILL.md` alongside any change they describe: MCP tools and their
  descriptions, draft editing, app metadata, the base app template, platform
  assets, the bridge, the CSP or sandbox, app databases, outbound network, and
  the app card banner.

## Conventions

- App ids are directory names and URL path segments, formatted as
  `microapp-<uuid>`. `is_valid_app_id` requires a canonical lowercase,
  hyphenated UUID after the prefix. It guards ids coming from the host UI and
  the source protocol.
- Keep TS types in `src/services/apps.ts` in sync with the Rust structs. Serde
  uses the Rust field names, so fields are snake_case (for example,
  `source_url`).
- Tauri command wrappers in `src/services/` should remain `async`/`await`.
- Prefer `async`/`await` over `.then()`/`.catch()` chains in host UI code.
- After creating or deleting an app, reload the app list from the backend
  rather than inserting or removing entries in local state.
- Prefer the shared `Dialog`, `Popover`, `Button` and icon components over
  ad-hoc UI markup.
- Prefer adding a page under `src/pages/` and a route in `router.ts` over
  putting logic in `App.tsx`.
- Keep documentation in sync in the same change: any change to behavior, setup,
  architecture, security, MCP tools, settings, platform APIs, or bundled
  resources must update the relevant `README.md`, `docs/`, or skill. Do not
  leave documentation updates for a follow-up.
- `README.md` is user-facing; do not make style-only or structural edits unless
  explicitly asked.
- Do not edit generated or local-only paths: `dist/`, `node_modules/`,
  `.microapps/`, and `src-tauri/target/`.
- Runtime-owned assets live under `src-tauri/resources/platform` and are
  served at `/platform/...`; never copy them into an app's `src/` directory.
- Document shared systems (settings, skills, bridge, commands, tool surfaces)
  by what they are, not by the features that currently use them. Keep
  feature-specific wording in that feature's own code, skill, prompt or
  description, so adding a feature does not require editing system docs.
- Keep comments terse: one short line where possible, and no multi-paragraph
  doc comments.

## Adding a Tauri command

1. Add an `async` handler in `src-tauri/src/handlers/commands.rs`.
2. Register it in the `generate_handler!` list in `handler()`.
3. Put business logic in the service functions (`apps::` / `editor::`), not in
   the command.
4. Add a typed wrapper in `src/services/apps.ts` and call it with `await`.
5. Run `cargo fmt`, `cargo test`, and `pnpm build`.

## Testing notes

- Rust tests live in `src-tauri/src/core/file_server.rs`,
  `src-tauri/src/services/apps.rs`, `src-tauri/src/services/database.rs`,
  `src-tauri/src/services/editor.rs`, `src-tauri/src/services/network.rs`,
  `src-tauri/src/services/package.rs` and
  `src-tauri/src/services/settings.rs`, and create temporary data directories
  under the system temp directory. Build
  contexts with `Context::for_test(data_dir)`, which supplies the test base-app
  path, default skills and a no-op UI controller. Clean up temp dirs in each
  test.
- Host UI testing is currently manual via `pnpm tauri dev`; there is no test
  runner to add tests to yet.
