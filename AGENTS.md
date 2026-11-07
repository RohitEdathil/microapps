# AGENTS.md

Guidance for coding agents working in this repository.

## Project

`microapps` is a Tauri 2 desktop runtime for self-contained apps. Each app is a
directory in the data store with a `metadata.json` and frontend files under
`src/frontend`. The host UI lists apps and mounts an app's frontend in a
sandboxed iframe served by a custom protocol.

- Host UI: React 19 + TypeScript + Vite (`src/`)
- Runtime: Rust 2024 + Tauri 2 (`src-tauri/src/`)
- Package manager: pnpm

## Commands

| Task | Command |
| --- | --- |
| Type-check + build host UI | `pnpm build` |
| Rust check | `cargo check` (in `src-tauri/`) |
| Rust tests | `cargo test` (in `src-tauri/`) |
| Format Rust | `cargo fmt` (in `src-tauri/`) |
| Run the app | `pnpm tauri dev` |
| Release build | `pnpm tauri build` |

There is no frontend linter or test runner configured. `pnpm build` runs `tsc`
and Vite, so it is the type-check and build gate. Keep `cargo fmt` clean and
make sure `cargo test` passes after Rust changes.

`pnpm dev` starts Vite alone; `pnpm tauri dev` starts Vite through Tauri's
`beforeDevCommand` and opens the desktop window.

## Layout

```
src/
├── main.tsx          React entry point
├── App.tsx           Router host + not-found fallback
├── router.ts         Hash routing, route table, query-param props
├── pages/
│   ├── ListPage.tsx  App grid
│   └── AppPage.tsx   Sandboxed app iframe
└── services/
    ├── apps.ts       Typed wrappers around Tauri commands
    └── bridge.ts     Host side of the app postMessage bridge

src-tauri/
├── resources/        Bundled runtime resources
│   ├── instructions.md  Guidelines for agents building an app
│   └── base_app/     Template copied into new apps
└── src/
    ├── lib.rs        Builder, plugins, protocol registration, setup
    ├── commands.rs   Tauri command handlers
    ├── apps.rs       AppService: list/get/frontend_dir/get_app_url
    ├── frontend.rs   microapp:// protocol (ServeDir + CSP)
    ├── config.rs     MICROAPPS_DATA_DIR / platform data dir
    └── store.rs      Data store directory initialization
```

Data store layout:

```
<data-dir>/apps/<app-id>/
├── metadata.json
└── src/frontend/
    ├── index.html
    ├── app.js
    └── styles.css
```

In development `.cargo/config.toml` sets `MICROAPPS_DATA_DIR=.microapps` (repo
root). `.microapps` is gitignored and contains the sample `first-app`; edits
there are local data, not source changes.

## Architecture

### Host UI and routing

- `App.tsx` is intentionally minimal: it calls `useRouter().getPage()` and
  renders the result, with the not-found markup kept locally.
- Routing is hash-based in `src/router.ts`: `#/list` and
  `#/app?appId=<id>`. The route table maps paths to components, and query
  parameters become page props.
- `PageProps` is `Record<string, string>`. Page components accept only string
  props and parse/validate anything else themselves.
- `router.ts` must stay a `.ts` file. It uses `createElement(Page, props)`
  rather than JSX.

### Rust backend

- `lib.rs` registers the async `microapp://` protocol and manages `Config` and
  `AppService` state in `setup`.
- All commands live in `commands.rs` and must be added to the
  `generate_handler!` list in `handler()`.
- Commands and `AppService` methods are `async`; file I/O uses `tokio::fs`.
  Convert `io::Error` to `String` only at the command boundary.
- `AppService::get_app_url` validates that the app's `index.html` exists and
  returns the protocol URL. `load_app` returns `LoadedApp { app, frontend_url }`.

### Frontend protocol and sandboxing

- `frontend.rs` serves `/<app-id>/<rest>` from
  `<data-dir>/apps/<app-id>/src/frontend`. It extracts the app id, validates it
  via `AppService::frontend_dir`, rewrites the URI to `/<rest>`, and delegates
  to `tower_http::services::ServeDir`.
- `ServeDir` handles traversal rejection, `index.html`, MIME types, ranges and
  conditional requests. Symlink containment is deliberately not checked:
  app files are created by the runtime. Do not reintroduce canonicalization
  unless the user asks.
- Every response gets `no-store`, CORS, `nosniff`, and the CSP from `app_csp`.
  The CSP lists the `microapp:` scheme explicitly because the sandboxed iframe
  has an opaque origin.
- `AppPage.tsx` uses `sandbox="allow-scripts"` only. Do not add
  `allow-same-origin`, host permissions, or relax the CSP.
- The bridge is a `postMessage` handshake: `microapps:ready` from the app and
  `microapps:init` with the app metadata in reply. It lives in
  `src/services/bridge.ts`; `AppPage.tsx` only wires the iframe and app
  metadata to it. Incoming messages are trusted only when
  `event.source === iframe.contentWindow`.

### Runtime resources

- Runtime-provided files live in `src-tauri/resources` and are bundled with
  `bundle.resources` as `resources/**/*`. Resolve them with
  `app.path().resolve("resources/base_app", BaseDirectory::Resource)`. In
  development Tauri copies them to `target/<profile>/resources`.
- `base_app` is the template copied into `<data-dir>/apps/<app-id>` when an app
  is created. Its `src/frontend/bridge.js` is read-only for app builders: do
  not edit it, and keep it in sync with the host bridge in
  `src/services/bridge.ts`.
- `instructions.md` is the guideline document given to agents that build apps.

## Conventions

- App ids are directory names and URL path segments. `is_valid_app_id` allows
  ASCII letters, digits, `-`, `.`, `_`, `~` only, so ids can be placed in URLs
  without percent-encoding. There is a TODO to move this validation into the
  app creation flow.
- Keep TS types in `src/services/apps.ts` in sync with the Rust structs. Serde
  uses the Rust field names, so fields are snake_case (`enabled_modules`,
  `frontend_url`).
- Tauri command wrappers in `src/services/apps.ts` should remain `async`/`await`.
- Prefer `async`/`await` over `.then()`/`.catch()` chains in frontend code.
- Prefer adding a page under `src/pages/` and a route in `router.ts` over
  putting logic in `App.tsx`.
- `README.md` is user-maintained. Do not modify it unless explicitly asked.
- Do not edit generated or local-only paths: `dist/`, `node_modules/`,
  `.microapps/`, and `src-tauri/target/`.
- Do not edit files marked read-only inside an app, such as
  `src/frontend/bridge.js`; they are provided and replaced by the runtime.

## Adding a Tauri command

1. Add an `async` handler in `src-tauri/src/commands.rs`.
2. Register it in the `generate_handler!` list in `handler()`.
3. Put business logic in `AppService` (or another service), not in the command.
4. Add a typed wrapper in `src/services/apps.ts` and call it with `await`.
5. Run `cargo fmt`, `cargo test`, and `pnpm build`.

## Testing notes

- Rust tests live in `src-tauri/src/frontend.rs` and create temporary data
  directories under the system temp directory. Clean up temp dirs in each test.
- Frontend testing is currently manual via `pnpm tauri dev`; there is no test
  runner to add tests to yet.
