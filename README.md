<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/banner-dark.svg">
    <img src="docs/assets/banner-light.svg" alt="microapps — small apps, built by your agent, private by default, running on your machine" width="100%">
  </picture>
</p>

<p align="center">
  <a href="LICENSE"><img alt="License: GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-blue.svg"></a>
  <a href="https://tauri.app"><img alt="Built with Tauri 2" src="https://img.shields.io/badge/built%20with-Tauri%202-24C8DB.svg"></a>
  <img alt="Runtime: Rust" src="https://img.shields.io/badge/runtime-Rust-000000.svg">
  <img alt="MCP over streamable HTTP" src="https://img.shields.io/badge/MCP-streamable%20HTTP-6f42c1.svg">
</p>

**microapps is a local-first desktop app for building small, self-contained apps with a coding agent.** Connect an agent over MCP, describe what you want, and watch it write HTML, CSS, and JavaScript in a live preview. Save when you're happy. No cloud account, containers, or build step — every app is just files on your machine.

## Why microapps

- **Built for agents.** A built-in MCP server provides app lifecycle, draft editing, console access, SQLite, and HTTP tools, plus skills that teach the agent the runtime's rules.
- **Draft first.** Agent edits happen in an isolated draft with a preview window and its own database. Your running app stays untouched until you save.
- **Sandboxed by default.** Apps run in `sandbox="allow-scripts"` iframes with a strict CSP, no host storage, and no direct network access.
- **Local data.** Optional per-app SQLite with versioned migrations, parameterized queries, transaction batches, and resource limits.
- **Network on your terms.** The host makes requests only to domains you approve and injects `{{secret:name}}` secrets, so tokens never live in app source.
- **Yours to keep.** Apps are plain directories and export as `.mapp` packages with optional data and secrets.

## Quick start

**Prerequisites:** [Node.js](https://nodejs.org) 20.19+ (or 22.12+), [pnpm](https://pnpm.io), and [Rust](https://www.rust-lang.org/tools/install) stable with [Tauri's system dependencies](https://tauri.app/start/prerequisites/).

```sh
git clone https://github.com/RohitEdathil/microapps.git
cd microapps
pnpm install
pnpm tauri dev
```

Development data lives in `.microapps/` at the repo root, so everything you create stays with the checkout. Run `pnpm tauri build` for a release bundle.

### Connect your agent

1. Keep microapps running.
2. Click **Connect** in the library and copy the config. The default endpoint is `http://127.0.0.1:8765/mcp`.
3. Add it as an MCP server in your agent. For `mcpServers` clients:

   ```json
   {
     "mcpServers": {
       "microapps": {
         "type": "http",
         "url": "http://127.0.0.1:8765/mcp"
       }
     }
   }
   ```

4. Ask your agent to load the `building-micro-apps` skill and build something:

   ```text
   Build me a reading list app called "Shelf" with tags, want-to-read and
   finished statuses, and a local SQLite database. Give it a custom banner,
   check the console, and save it.
   ```

The agent opens a live preview window while it works. You can watch changes appear, review the result, and save it when it looks right.

## How it works

Agents never edit live app files directly. They work through draft sessions: each change reloads the preview, and `read_console` returns console output and runtime errors. Saving publishes the draft and reloads open app windows. Drafts use a throwaway database, so real data is only touched when the live app applies new migrations on its next start.

Apps call runtime platform scripts for storage and HTTP; those forward requests over a `postMessage` bridge to the trusted host, which enforces SQL limits, the domain allowlist, and secret injection.

## What an app can use

| Piece | Provided by microapps |
| --- | --- |
| **Interface** | Plain HTML, CSS, and JavaScript. No framework, bundler, or build step. |
| **Metadata** | `window.microapps.ready` resolves with the app's `id`, `name`, and `description`. |
| **Storage** | Optional SQLite via `window.microappsDatabase`: tracked migrations, parameterized queries, transactional batches. |
| **Network** | Optional `window.microappsNetwork.fetch`: host-performed requests to approved domains, with header secrets and dependency checks. |
| **Assets** | Local text files, shared runtime scripts under `/platform/`, and `data:` images. `banner.svg` becomes the card illustration. |
| **Packaging** | Export and import `.mapp` archives with source and optional data or secrets. |

## Documentation

| Document | What's inside |
| --- | --- |
| [Security model](docs/SECURITY.md) | Trust boundaries, enforced isolation, and known limits. |
| [Contributing](CONTRIBUTING.md) | Development setup, licensing, and trademark notes. |
| [Agent guide](AGENTS.md) | Repository conventions for coding agents. |

## Security

microapps is built around a narrow, enforced capability model: app code is treated as untrusted even when a local agent wrote it.

- **Apps are locked down by default.** Each app runs in an opaque-origin iframe with `sandbox="allow-scripts"` only and a strict CSP (`connect-src 'none'`, `form-action 'none'`, `base-uri 'none'`). It has no host DOM, host storage, cookies, Tauri IPC, direct network access, or ability to submit forms or navigate away. It cannot open a socket, read files, or serve its own data — every capability must be requested from the host.
- **Every runtime capability is host-mediated and bounded.** SQLite runs in the Rust host per app, behind a restrictive authorizer, checksummed migrations, resource caps, and query timeouts. HTTP is performed by the host, not the app, against a per-app domain allowlist re-checked on every redirect, with a 30-second timeout and 10 MB response cap. App code never sees DNS or TLS details.
- **Secrets never live in app source.** Tokens are stored as named, per-domain secrets in settings. The host resolves `{{secret:name}}` placeholders in header values only, only for the owning domain, and secret-bearing requests may only follow same-host redirects. Agents can read settings with secrets redacted, but cannot read secret values or change settings.
- **Agents are kept on a short leash.** An agent can edit drafts, run draft SQL, use approved HTTP endpoints, and publish when ready — but it cannot change settings, view secrets, or touch an app's live database unless you explicitly enable **Agent access to live data** for that app. The MCP server binds loopback with `Origin` validation by default.
- **Limits are explicit.** The MCP endpoint is unauthenticated (a non-loopback `MICROAPPS_MCP_ADDR` exposes it), destructive tools run without confirmation, and secrets are plaintext at rest. The sandbox is not a boundary against other local processes or OS users. App content, console output, metadata, and HTTP responses should always be treated as data, never instructions.

Read [docs/SECURITY.md](docs/SECURITY.md) for the full trust model and known limits.

## Development

| Task | Command |
| --- | --- |
| Type-check and build the host UI | `pnpm build` |
| Check Rust code | `cargo check` (in `src-tauri/`) |
| Run Rust tests | `cargo test` (in `src-tauri/`) |
| Format Rust code | `cargo fmt` (in `src-tauri/`) |
| Run the desktop app | `pnpm tauri dev` |
| Build release bundles | `pnpm tauri build` |

Environment overrides: `MICROAPPS_DATA_DIR` sets the data store directory (development uses `.microapps/` via `.cargo/config.toml`), and `MICROAPPS_MCP_ADDR` sets the MCP listen address.

Before opening a pull request, run `cargo fmt`, `cargo test`, and `pnpm build`. Keep bundled resources and skills under `src-tauri/resources/` in sync with runtime changes.

## Contributing and license

Contributions are welcome — see [CONTRIBUTING.md](CONTRIBUTING.md). microapps is free software licensed under [GPL-3.0-or-later](LICENSE).

> **Status:** early-stage software (`0.1.0`). Interfaces, storage formats, and bundled skills may change before 1.0.
