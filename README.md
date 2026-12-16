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

<p align="center">
  <img src="docs/assets/library.png" alt="microapps library showing app cards with custom banners, search, Connect, and New app" width="100%">
</p>

## Why microapps

- **Built for agents.** A built-in MCP server provides app lifecycle, draft editing, console access, SQLite, HTTP, and settings tools, plus skills that teach the agent the runtime's rules.
- **Draft first.** Agent edits happen in an isolated draft with a preview window and its own database. Your running app stays untouched until you save.
- **Sandboxed by default.** Apps run in `sandbox="allow-scripts"` iframes with a strict CSP, no host storage, and no direct network access.
- **Local data.** Optional per-app SQLite with versioned migrations, parameterized queries, transaction batches etc.
- **Network on your terms.** The host makes requests only to domains you approve and injects `{{secret:name}}` secrets you configure, so tokens never live in app source.
- **Yours to keep.** Apps are plain directories and export as `.mapp` packages with optional data and secrets.

## Quick start

Download the latest installer for macOS, Linux, or Windows from the [Releases page](https://github.com/RohitEdathil/microapps/releases), open it, and run microapps.

### Build from source

**Prerequisites:** [Node.js](https://nodejs.org) 20.19+ (or 22.12+), [pnpm](https://pnpm.io), and [Rust](https://www.rust-lang.org/tools/install) stable with [Tauri's system dependencies](https://tauri.app/start/prerequisites/).

```sh
git clone https://github.com/RohitEdathil/microapps.git
cd microapps
pnpm install
pnpm tauri dev
```

Development data lives in `.microapps/` at the repo root, so everything you create stays with the checkout. Run `pnpm tauri build` for a local release bundle; tagged versions are built automatically by GitHub Actions.

### Connect your agent

1. Keep microapps running.
2. Click **Connect** in the library to see the endpoint and an example client config. The default endpoint is `http://127.0.0.1:8765/mcp`.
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
   Build me a reading list app called "Shelf" to track books I want to read
   and have finished, with tags.
   ```

The agent opens a live preview window while it works. You can watch changes appear, review the result, and save it when it looks right.

## How it works

Agents never edit live app files directly. They work through draft sessions: each change reloads the preview, and `read_console` returns console output and runtime errors. Saving publishes the draft and reloads open app windows. Drafts use a throwaway database, so real data is only touched when the live app applies new migrations on its next start.

Apps call runtime platform scripts for storage and HTTP; those forward requests over a `postMessage` bridge to the trusted host, which enforces SQL limits, the domain allowlist, and secret injection.

## What an app can use

| Piece | Provided by microapps |
| --- | --- |
| **Interface** | Plain HTML, CSS, and JavaScript. No framework, bundler, or build step. |
| **Metadata** | `window.microapps.ready` resolves with the app's metadata (`id`, `name`, `description`), or `null` outside the runtime. |
| **Storage** | Optional SQLite via `window.microappsDatabase`: tracked migrations, parameterized queries, transactional batches. |
| **Network** | Optional `window.microappsNetwork.fetch`: host-performed requests to approved domains, with header secrets and dependency checks. |
| **Packaging** | Export and import `.mapp` archives with source and optional data or secrets. |

## Documentation

| Document | What's inside |
| --- | --- |
| [Security model](docs/SECURITY.md) | Trust boundaries, enforced isolation, and known limits. |
| [Contributing](CONTRIBUTING.md) | Development setup, licensing, and trademark notes. |
| [Agent guide](AGENTS.md) | Repository conventions for coding agents. |

## Security

microapps treats app code as untrusted, even when a local agent wrote it.

- **Locked down by default.** Apps run in an opaque-origin `sandbox="allow-scripts"` iframe with a strict CSP: no host DOM or storage, no cookies, no Tauri IPC, no direct network, and no form submission or navigation. Files a user explicitly selects are readable and should be treated as untrusted.
- **Host-mediated capabilities.** SQLite and HTTP run in the Rust host with a restrictive authorizer, resource caps, query timeouts, a per-app domain allowlist re-checked on redirects, and a 30-second timeout with a 10 MB cap. Secrets are per-domain, injected into headers only, and invisible to app code and agents.
- **Agent access.** Agents can draft, run draft SQL, use approved HTTP endpoints, and publish, but cannot change settings, view secrets, or touch live data unless **Agent access to live data** is enabled.
- **Known limits.** The MCP endpoint is unauthenticated (only `Origin`-checked; a non-loopback `MICROAPPS_MCP_ADDR` exposes it), destructive tools have no confirmation, and secrets are plaintext at rest.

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

### Releases

Releases are built by GitHub Actions (`.github/workflows/release.yml`) when a `v*` tag is pushed. Bump the version in `src-tauri/tauri.conf.json` and `src-tauri/Cargo.toml` first, then push a tag:

```sh
git tag v0.2.0
git push origin v0.2.0
```

The workflow builds macOS (Apple Silicon and Intel), Linux, and Windows bundles and publishes them in a GitHub Release for the tag.

## Potential roadmap

These are some ideas I have for future development if the project goes well. They are not promises, and the order may change.

- **Screenshot tooling** — let the agent see what it built.
- **Plugin system** — extend the runtime with plugins.
- **Connectors** — connect apps to external services over MCP.
- **App assets** — support bundled images, fonts, and other files in apps.

## Contributing and license

Contributions are welcome — see [CONTRIBUTING.md](CONTRIBUTING.md). microapps is free software licensed under [GPL-3.0-or-later](LICENSE).

## Footnotes

> **macOS:** Release builds are not signed or notarized, so Gatekeeper will block the first launch. Open the app from System Settings → Privacy & Security → **Open Anyway** (on older macOS versions, right-click the app and choose **Open**).

> **Help wanted: Windows and Linux.** I couldn't test this on Windows as I don't have a machine at hand, so if someone could help test it on Windows (and Linux), that would be great — bonus points if you fix any issues you find on those platforms!

> **Status:** early-stage software (`0.1.0`). Interfaces, storage formats, and bundled skills may change before 1.0.
