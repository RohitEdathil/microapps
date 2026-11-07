# Building a micro app

These guidelines apply to any agent creating or modifying an app under
`<data-dir>/apps/<app-id>/`. Read them before writing code.

## App layout

An app is a directory whose name is the app id:

```
<app-id>/
├── metadata.json
└── src/
    └── frontend/
        ├── index.html
        ├── app.js
        ├── bridge.js
        └── styles.css
```

- `metadata.json` is required and lives at the app root.
- `src/frontend/index.html` is required; it is the app entry point.
- All other frontend files are yours to organize, as long as they stay under
  `src/frontend/`.
- New apps are copied from the runtime's base app, which already contains
  `metadata.json` and the `src/frontend/` skeleton.

## Read-only files

Some files are provided and owned by the runtime.

- `src/frontend/bridge.js` is **read-only**. Do not edit, rename, move, or
  delete it, and do not overwrite it with your own version.
- Treat any file marked `READ-ONLY` the same way.
- The runtime may replace read-only files when the app is upgraded, so changes
  to them are lost.

## Host communication

Load `bridge.js` before your own scripts and use it for everything:

```html
<script src="./bridge.js" defer></script>
<script src="./app.js" defer></script>
```

```js
const app = await window.microapps.ready;

console.log(app.name, app.enabled_modules);
```

- `window.microapps.ready` resolves with the app metadata (`id`, `name`,
  `description`, `enabled_modules`).
- When the page is opened outside the runtime (for example, a plain browser
  preview), `ready` resolves to `null`.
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

- Reference files with relative paths from `index.html`, for example
  `./styles.css`, `./app.js`, `./bridge.js`.
- Do not use absolute paths, `..` traversal, or paths outside `src/frontend/`.
- Prefer plain HTML, CSS and JavaScript. There is no build step: the runtime
  serves these files as they are.

## Metadata

`metadata.json` describes the app:

```json
{
  "name": "My App",
  "desc": "What the app does.",
  "modules": []
}
```

- `name` is required and shown in the host UI.
- `desc` is optional (`description` is accepted as an alias).
- `modules` is an optional array of enabled module names.
- The app id is the directory name and accepts only ASCII letters, digits,
  `-`, `.`, `_` and `~`.

## Checklist

Before finishing, confirm:

- [ ] `metadata.json` exists at the app root and has a `name`.
- [ ] `src/frontend/index.html` exists and loads `./bridge.js` before app code.
- [ ] `bridge.js` is unchanged.
- [ ] The app reads metadata through `window.microapps.ready`.
- [ ] Every asset is local and referenced with a relative path.
- [ ] There is no network access, storage, popup, form, or navigation.
- [ ] No inline scripts, `eval`, or Tauri APIs are used.
