# Virtual Desktop quick start

[简体中文](quick-start.md) · [Live demo](https://idea2crate.github.io/Idea2Crate/examples/notes/) · [Run locally](#run-locally) · [Bring an egui app](#bring-an-egui-app) · [Export a demo](#export-a-demo) · [Parallel tests](#run-tests-in-parallel)

Start with the demo to try the desktop. To run a packaged app, you only need the CLI. Building your own app also requires Rust and a matching `wasm-bindgen` CLI.

## Run locally

Download the archive for Apple silicon or Linux x86-64 and the matching `.sha256` file from [Releases](https://github.com/Idea2Crate/Idea2Crate/releases). Replace `ARCHIVE` with the full file name. Stop if verification fails.

```sh
shasum -a 256 -c ARCHIVE.sha256 && tar -xzf ARCHIVE
```

On macOS, check the self-signed CLI against the bundled `SECURITY.md` before running it. The CLI has no Apple notarization.

```sh
cd virtual-desktop
./bin/i2app --version
./bin/i2app run --open notes -p 0 --no-system-clipboard
```

Open the printed URL, save a document as `trip.txt` in Notes, then double-click it in Files. Open the same URL in another tab to start a separate desktop. Press Ctrl+C in the terminal to stop the server.

Below, `i2app` refers to the executable in `bin/`. Keep its sibling `apps/` directory and the archive's `share/` directory in place. To try a trusted `.i2app` package, drag it onto the desktop and review the permissions. Reloading discards temporary installations and file changes. Apps on the same desktop share an origin.

### Choose which apps open

```sh
i2app run a.i2app b.i2app --no-open c.i2app --no-open d.i2app
i2app run --open notes --open files
```

The first command starts A and B and adds C and D for later. The second starts two built-in apps. The same rules apply to a desktop export. Use `--no-open` once per package and `--open` once per built-in app. With no apps specified, `run` shows an empty desktop.

## Bring an egui app

Match the launcher, macro and CLI to the same release or commit. For a packaged release, use the dependencies documented at that tag. For example, the released `v1.0.0-alpha.5` uses egui/eframe 0.37.

```toml
[lib]
crate-type = ["cdylib"]

[dependencies]
idea2crate-virtual-desktop = { version = "=1.0.0-alpha.5", git = "https://github.com/Idea2Crate/Idea2Crate", tag = "v1.0.0-alpha.5", features = ["launcher"] }
eframe = { version = "0.37", default-features = false, features = ["glow", "default_fonts"] }
```

Current source requires Rust 1.101.0 or later and egui/eframe 0.38.1. Replace the SDK's `version` and `tag` with `rev = "<full commit SHA>"` and build the CLI and standard library from that revision. Update any direct `egui` and `egui-winit` dependencies alongside `eframe`. Check for one egui version with `cargo tree --target wasm32-unknown-unknown -i egui`.

Export your app factory once per Wasm module. Replace `MyApp` with your app's type. The [Notes entry point](../../../examples/notes/src/main.rs) shows how to reuse the same factory in a native binary.

```rust,ignore
#[idea2crate_virtual_desktop::wasm_bindgen]
fn create_app() -> eframe::AppCreator<'static> {
    Box::new(|cc| Ok(Box::new(MyApp::new(cc))))
}
```

With the `wasm32-unknown-unknown` target installed, build the library and check the resolved binding version. For file access or Rust threads, first follow [Files and threads](#files-and-threads).

```sh
cargo build --release --lib --target wasm32-unknown-unknown
cargo tree --locked --target wasm32-unknown-unknown -i wasm-bindgen --depth 0
wasm-bindgen --version
```

The `wasm-bindgen` executable must match the crate in your lockfile. Use `--wasm-bindgen PATH` to select a particular executable. Substitute your library's output name for `my_app`.

```sh
i2app pack target/wasm32-unknown-unknown/release/my_app.wasm -o target/my_app.i2app
i2app run target/my_app.i2app -p 0 --no-system-clipboard
```

For local iteration, pass the raw `.wasm` directly to `run`. Keep native-only dependencies behind target conditions and provide browser implementations or test fixtures for OS services. The desktop runs the app inside a Worker and needs OffscreenCanvas and WebGL 2 support.

### Files and threads

Look up downloaded releases in the [Rust compatibility table](https://idea2crate.github.io/Idea2Crate/#rust). A source build can use a newer compiler under the same CLI version. Run `i2app sysroot list` in current source builds to compare compiler commits and thread modes. Add `--json` for scripts. With any version, `i2app cargo-config` verifies an exact match before printing a configuration path.

For a source build, start at the repository root with the [pinned toolchain](../../../rust-toolchain.toml), Python 3.11 or later and an empty output directory for the standard library. The build script downloads and verifies the official Rust source archive.

```sh
cargo build --release --locked -p idea2crate-virtual-desktop --features cli --bin i2app
bash scripts/build-virtual-desktop.sh sysroot target/share/i2app/sysroots
target/release/i2app sysroot list
```

When you return to your own project, use the CLI you just built. Set `RUSTUP_TOOLCHAIN` in the shell or use the same `RUSTC` for both `i2app cargo-config` and Cargo. The threaded build is the default. Use `--single-threaded` only with a matching single-threaded library.

To try a live mount, create a sample `draft.txt` in your project directory first.

```sh
cargo build --release --lib --target wasm32-unknown-unknown --config "$(i2app cargo-config)"
i2app run target/wasm32-unknown-unknown/release/my_app.wasm --mount ./draft.txt:notes/draft.txt
```

The app reads `notes/draft.txt` with `std::fs`. Changes stay in memory. New files under `/workspace` are shared across apps on that page. Use a worker thread for blocking operations. See the [Notes build](../../../examples/notes/README.en.md#build-from-source) for a complete example.

## Export a demo

Choose a new or empty output directory. The first command exports a standalone app, the second puts it on the desktop, and the third opens the built-in Notes app.

```sh
i2app export-site target/my_app.i2app -o target/app
i2app export-site --desktop target/my_app.i2app --no-system-clipboard -o target/demo
i2app export-site --open notes --no-system-clipboard -o target/notes
```

Serve the whole directory over HTTPS or loopback HTTP. For GitHub Pages, use the output directory as the Pages artifact. File paths can be relative to the repository subpath. Include only public resources with `--copy`. The generated service worker may reload the page once to enable cross-origin isolation. See the [static site layout](static-site.en.md).

## Run tests in parallel

Start the local desktop with `i2app run --open notes -p 0 --no-system-clipboard`. This requires the Notes package in the CLI's `apps/` directory. If you [built Notes from source](../../../examples/notes/README.en.md#build-from-source), use the URL from that example instead. Download the matching client next to your Playwright script using the printed URL.

```sh
curl -fS http://127.0.0.1:49152/client.mjs -o client.mjs
```

This example assumes a running Playwright `browser` and the desktop URL in `demoUrl`. The two tasks share one server. Each opens a separate desktop. Both finish typing before either reads the result.

```js
import assert from 'node:assert/strict';
import {VirtualDesktopPage} from './client.mjs';

const contexts = await Promise.all([browser.newContext(), browser.newContext()]);
try {
  const editors = await Promise.all(contexts.map(async (context, i) => {
    const page = await context.newPage();
    await page.goto(demoUrl);
    const app = new VirtualDesktopPage(page, {canvas: 'canvas[data-app-id="org.idea2crate.notes"]'});
    await app.ready();
    await app.waitForSnapshot(({controls}) => controls.some(c => c.key === 'NoteText'));
    const editor = app.byKey('NoteText');
    await editor.fill('Draft ' + i);
    return editor;
  }));
  const notes = await Promise.all(editors.map(editor => editor.read()));
  assert.deepEqual(notes.map(note => note.value), ['Draft 0', 'Draft 1']);
} finally {
  await Promise.all(contexts.map(context => context.close()));
}
```

The [repository test](../../../tests/browser/parallel.mjs) also checks cut and paste, multiple display scales and reset. The [browser client](overview.en.md#browser-tests) observes controls and sends input. Verify native permissions, shortcuts and window behavior on the target OS.
