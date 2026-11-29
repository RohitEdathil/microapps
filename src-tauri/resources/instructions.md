# Building a micro app

These guidelines apply to any agent creating or modifying an app under
`<data-dir>/apps/<app-id>/`. Read them before writing code.

## App layout

An app is a directory whose name is the app id:

```
<app-id>/
├── metadata.json
└── src/
    ├── index.html
    ├── app.js
    └── styles.css
```

- `metadata.json` is required and lives at the app root.
- `src/index.html` is required; it is the app entry point.
- All other app files are yours to organize, as long as they stay under
  `src/`.
- `src/banner.svg` is optional but recommended; add it to override the default
  card banner.
- New apps are copied from the runtime's base app, which already contains
  `metadata.json` and the `src/` skeleton.
- Runtime-provided files, such as the host bridge, are not part of the app
  directory. They are served from `/platform/` and shared by every app.

## App card banner

The host shows a default banner on the app's card. Creating a custom
`src/banner.svg` is always recommended so the app is easy to recognize.

- Add the banner at `src/banner.svg` to override the runtime's default.
- Use a wide illustration, around 8:3. The host crops it to fit the card, so
  keep important details near the center.
- Your banner is served like any other app asset, so you can also reference it
  from your own UI with `./banner.svg`.

## Runtime-provided files

Files under `/platform/` are provided and owned by the runtime.

- `/platform/scripts/bridge.js` is the host bridge and is **read-only**. Load
  it from that URL; do not copy it into `src/` or overwrite it with your own
  version.
- Treat any file under `/platform/` as read-only.
- The runtime may replace these files when the app is upgraded, so changes to
  them are lost.

## Host communication

Load the platform bridge before your own scripts and use it for everything:

```html
<script src="/platform/scripts/bridge.js" defer></script>
<script src="./app.js" defer></script>
```

```js
const app = await window.microapps.ready;

console.log(app.name, app.description);
```

- `window.microapps.ready` resolves with the app metadata (`id`, `name`,
  `description`).
- The bridge also reports `console` output and uncaught errors to the host, so
  `read_console` can show them while you edit. Keep the bridge loaded for this
  to work.
- When the page is opened outside the runtime, platform files are not served,
  so `window.microapps` may be undefined. Guard access if you support plain
  browser previews.
- Never call `window.parent.postMessage` yourself and never listen for
  `microapps:*` messages directly. `bridge.js` owns the handshake.

## Sandbox and CSP constraints

The app runs in an iframe with `sandbox="allow-scripts"`, so its origin is
opaque and it is untrusted. The runtime also sends a strict Content Security
Policy with every response.

- **No network.** `fetch`, `XMLHttpRequest`, WebSockets, remote scripts, remote
  styles, remote fonts and remote images are all blocked. Bundle every asset
  with the app.
- **No inline scripts.** Use external `.js` files only. Inline `<script>` blocks
  and `onclick="..."`-style attributes are blocked. Inline CSS and `<style>`
  blocks are allowed.
- **No `eval` or `new Function`.**
- **No forms, popups, downloads, or top-level navigation.**
- **No storage.** `localStorage`, `sessionStorage`, `IndexedDB` and cookies are
  unavailable because the origin is opaque. Keep state in memory.
- **No Tauri APIs**, no host DOM access, and no host storage. Do not try to
  escape the sandbox.

## Assets

- Reference your own files with relative paths from `index.html`, for example
  `./styles.css` and `./app.js`.
- Reference runtime-provided files with their `/platform/...` URL, for example
  `/platform/scripts/bridge.js`.
- Do not use other absolute paths, `..` traversal, or paths outside `src/`.
- Prefer plain HTML, CSS and JavaScript. There is no build step: the runtime
  serves these files as they are.

## Metadata

`metadata.json` describes the app:

```json
{
  "name": "My App",
  "desc": "What the app does."
}
```

- `name` is required and shown in the host UI.
- `desc` is optional (`description` is accepted as an alias).
- `last_viewed_at` is written by the runtime when the app is opened; app code
  does not need to read or change it.
- The app id is the directory name, formatted as `microapp:<uuid>`.

## Editing an app

Do not change an app's files while it is running. Start editing first, so the
live app never renders a half-written file:

1. `start_session` with the app id. Changes you make are held until you save.
   The response includes a `source_url` that serves your working copy if you
   want to preview it.
2. `read_file`, `write_file`, `edit_file`, `grep`, `create_dir` and `list_dir`
   work on the app, using the same app id. Paths are relative to the app root,
   where `index.html` is the entry point, so `styles.css` means the stylesheet
   next to it. Paths that are absolute, contain `..`, or use `:` or `\` are
   rejected. `read_file` takes an optional line `offset` and `limit`, and
   `edit_file` replaces an exact string (set `replace_all` for every
   occurrence), so prefer it over rewriting a whole file with `write_file`.
   `grep` searches file contents by regex and reports path, line and column;
   pass `paths` to narrow it to files or directories.
3. `read_console` reads `console` output and uncaught errors from the app
   running in the edit window. It returns up to `limit` events (default 100)
   newer than the `after` Unix millisecond timestamp, along with the oldest and
   newest timestamps currently buffered. The buffer keeps the latest 2000
   events. Pass the previous `newest_timestamp` as `after` to fetch only new
   output. The window reloads when files change, so errors from the reloaded
   draft appear here. Capture requires the app to load
   `/platform/scripts/bridge.js`.
4. `save_session` publishes your changes to the running app. You can keep
   editing and save again.
5. `end_session` stops editing and discards anything you did not save.

An app can be edited once at a time: starting again replaces any unsaved
changes, so save before you restart.

## Checklist

Before finishing, confirm:

- [ ] `metadata.json` exists at the app root and has a `name`.
- [ ] `src/index.html` exists and loads `/platform/scripts/bridge.js` before
      app code.
- [ ] No copy of `bridge.js` exists under `src/`.
- [ ] A custom `src/banner.svg` was created and fits the card (creating one is
      always recommended).
- [ ] The app reads metadata through `window.microapps.ready`.
- [ ] Every asset is either local under `src/` or a `/platform/...` URL.
- [ ] There is no network access, storage, popup, form, or navigation.
- [ ] No inline scripts, `eval`, or Tauri APIs are used.
