# microapps

A self-contained app runtime. Each micro app is a directory in the data store
and ships HTML, CSS and JavaScript that the runtime serves in isolation.

## Development

```sh
pnpm install
pnpm tauri dev
```

During development the data store is `.microapps`, so the sample `first-app`
appears in the app list.
