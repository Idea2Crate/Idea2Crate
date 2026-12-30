# Idea2Crate Virtual Desktop

[简体中文](../README.md) · [Quick start](quick-start.en.md) · [Notes example](../../../examples/notes/README.en.md) · [Live demo](https://idea2crate.github.io/Idea2Crate/examples/notes/)

Run your egui interface in the browser to share a demo or test it in parallel. The host manages windows, the workspace and a clipboard for each desktop. Your app supplies the UI, test data and adapters for native services.

## Build and run

Use the [launcher and CLI from the same revision](quick-start.en.md#bring-an-egui-app). The SDK is a Git dependency. The `launcher` feature exports a WebAssembly `start()` function from your eframe app factory. The `cli` feature builds `i2app`.

```sh
cargo build --release --lib --target wasm32-unknown-unknown
i2app pack target/wasm32-unknown-unknown/release/my_app.wasm -o target/my_app.i2app
i2app run target/my_app.i2app -p 0 --no-system-clipboard
```

Open the loopback URL printed by the server. For a quick development cycle, pass the raw `.wasm` file directly to `run`. Both commands need a matching `wasm-bindgen` executable when they read raw Wasm. Running a packaged app needs only the CLI and the bundle.

- `run --mount` exposes a local file read-only. `pack --copy` and `export-site --copy` include a copy in the output. Each option accepts `source:destination` and can be repeated.
- Use the [matching Wasm standard library](quick-start.en.md#files-and-threads) for `std::fs` and `std::thread`. Apps on the same desktop share files they create in `/workspace`. Reloading clears changes.
- Use [static export](static-site.en.md) for a standalone app or a complete desktop with the Dock, built-in apps and window management.

## Windows and capture

Use `show_viewport_deferred` for a separate window and standard egui commands to move, resize or focus it. The host lays out `desktop::tooltip(&response, text)` over the desktop so a small child window can show the entire hint.

On success, `desktop::request_capture(&ctx)` returns a request. Call `request.poll(&ctx)` each frame until you receive pixels and window targets in paint order or an error. Drop the request to cancel. A standalone preview sees only its own visible layers. Capturing other apps or the wallpaper requires permission inside the virtual desktop. You can change it in **System Settings → Security**.

Use `pack --icon app.png` for a square PNG up to 512 KiB. Send `egui::ViewportCommand::Icon` to the root viewport for a temporary icon. Closing the app or sending `Icon(None)` restores the default.

## Browser tests

Start with the [parallel Notes example](quick-start.en.md#run-tests-in-parallel). Use the matching `client.mjs` and a fresh Playwright `BrowserContext` per task. The client reads egui state through a bridge and sends ordinary browser input.

- Call `ready()` on first load and after navigation. It waits for the first egui frame. Wait separately for async work with `waitForSnapshot()`.
- For multiple apps, pass `{canvas: selector}` to select the app by `data-app-id`. Locate controls with `byKey(key, {windowId})` or `control(role, name)`. Scroll offscreen controls into view and disambiguate repeated names by window.
- The client looks up each control again before acting. A drag releases the mouse on failure. `settle()` waits for two animation frames.
- Snapshot schema 2 reports bounds in egui points. Multiply by `zoom_factor` and add the canvas content origin for CSS coordinates. Keep the canvas free of CSS transforms and borders. Window and control IDs are local to an instance.
- `reset()` recreates the app when enabled. Files and the clipboard on a shared desktop survive an app reset. Reload the page for a fresh desktop. Add `?observe` to disable reset.

Run [browser tests](../../../tests/browser/) for browser behavior. Check native window management, permissions, global shortcuts and clipboard integration on each target OS.

## Existing Web hosts

The launcher manages the session, WebRunner and app lifecycle. Use `launch_on` for a custom canvas or WebOptions. A custom page can use `mount(start)` from `launch.mjs` to create and recreate the app.

If you already manage a WebRunner, enable `web` and retain the bridge for the lifetime of the page.

```rust,ignore
let session = idea2crate_virtual_desktop::BrowserSession::install(&cc.egui_ctx);
let bridge = idea2crate_virtual_desktop::web::AgentBridge::install(&cc.egui_ctx, &session)?;
```

The bridge reads accessibility output and handles clipboard events. Supply `labelled_by` or `accessible_name` for unnamed controls and standard widget information for custom drawing. A manually installed bridge provides observation and clipboard isolation. The host controls the app lifecycle.

[MIT license](../LICENSE). The original extracted code is copyright the Snip2Pin contributors.
