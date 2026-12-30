# Virtual Desktop static sites

[简体中文](static-site.md) · [Quick start](quick-start.en.md) · [Live demo](https://idea2crate.github.io/Idea2Crate/examples/notes/)

Use `i2app export-site` to create a directory you can serve from a domain root or a project subpath. Keep the entire directory together and open its `index.html` over HTTPS or loopback HTTP. See [export commands](quick-start.en.md#export-a-demo).

## Full desktop

`i2app export-site --open notes --no-system-clipboard -o site` opens Notes on a desktop with the built-in apps found beside the CLI. Multiple input packages select desktop mode automatically. For a single package, add `--desktop` to keep the Dock and workspace.

- `workspace.mjs` reads `catalog.json` to build the Dock and start the selected apps. Other apps load when opened.
- `apps/<app-id>/<digest>/` holds each app's JavaScript, Wasm, icon and files. A changed app gets a new directory so the bindings and binary stay together.
- `site-isolation.mjs` supplies cross-origin isolation headers and revalidates the desktop entry points. It also handles resources for packages installed in the current page.
- `--link` adds a resource to the desktop version dialog. Local files go into `links/`. Include only files visitors may download.

## Standalone app

A single input without `--desktop`, `--open` or `--no-open` opens directly in its own page.

| Output | Purpose |
| --- | --- |
| `index.html` | Canvas, loading status and optional download and resource links |
| `launch.mjs` | Starts the app, reports startup errors and releases the instance when the page closes |
| `client.mjs` | Browser client for [UI tests](overview.en.md#browser-tests) |
| `app.js`, `app_bg.wasm` | App bindings and Wasm binary, with any additional modules at their original relative paths |
| `files/`, `mounts.json`, `mounts.mjs` | Packaged resources, extra files from `--copy` and the mount manifest |
| `links/`, `version.json` | Linked files and package metadata |
| `.nojekyll`, `LICENSE.txt` | Static hosting on GitHub Pages and the Virtual Desktop license |

The base name depends on the input. When exporting a Wasm or JS entry with `--name`, the CLI groups bindings and nested modules in a content-specific `app-…/pkg/` directory. The host supplies the threading runtime. Preserve the generated paths when uploading.

## First load and updates

The browser loads the entry point, JS and Wasm together. Threaded builds require cross-origin isolation. When needed, the generated service worker adds the headers and reloads the page once. The scope stays within the export directory.

Use `--no-service-worker` if your server or existing worker already supplies the required headers. This disables local package installation in the browser. Revalidate root files on each visit with `Cache-Control: no-cache` so readers receive the new catalog after an update.

The threaded standard library reads the manifest before `start()` and requests file ranges as needed. If the host ignores ranges, the browser can use the full response. Single-threaded builds load the files at startup. Changes stay in memory until the page reloads.
