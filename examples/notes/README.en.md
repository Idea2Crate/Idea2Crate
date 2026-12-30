# Run Notes on Virtual Desktop

[简体中文](README.md) · [Live demo](https://idea2crate.github.io/Idea2Crate/examples/notes/) · [Quick start](../../crates/idea2crate-virtual-desktop/docs/quick-start.en.md)

Notes shares the [app factory](src/main.rs), [editor](src/app.rs), file picker and `std::fs` code between the native and browser builds. The native entry calls `eframe::run_native`. The WebAssembly entry uses `launcher` to export `start()`.

## Try it

1. In Notes, type a few lines and choose **Save as…** to save `trip.txt`.
2. Open Files from the Dock. Double-click `trip.txt` to return to the saved document.
3. Open another tab at the same URL. You can still open the bundled `example.txt`, but `trip.txt` belongs to the first tab. Reloading that tab discards the new file.

Use **New** for another window. Press Ctrl+F to find text, Enter to select a match, Ctrl+G or Ctrl+Shift+G to move between matches, and Esc to close the search bar. On macOS use Command in place of Ctrl.

## Build from source

Run `cargo run --release --locked -p virtual-desktop-notes` at the repository root for the native app.

From the repository root, [build the CLI and threaded standard library](../../crates/idea2crate-virtual-desktop/docs/quick-start.en.md#files-and-threads) and check that the two versions below match.

```sh
cargo tree --locked --target wasm32-unknown-unknown -i wasm-bindgen --depth 0
wasm-bindgen --version
```

Generate the icons from SVG, then build and package Notes with the pinned Rust toolchain and the `wasm32-unknown-unknown` target.

```sh
cargo run --release --locked -p virtual-desktop-tools --example icons
cli=./target/release/i2app
wasm=target/wasm32-unknown-unknown/release/virtual-desktop-notes.wasm
cargo build --release --locked -p virtual-desktop-notes --target wasm32-unknown-unknown \
  --config "$("$cli" cargo-config)"
"$cli" pack "$wasm" --app-id org.idea2crate.notes --name Notes --app-version 0.1.0 \
  --icon target/desktop-icons/notes.png -c examples/notes/example.txt:example.txt -o target/web/notes.i2app
"$cli" run target/web/notes.i2app -p 0 --no-system-clipboard
```

Open the printed loopback URL. The package includes `example.txt`. For a live mount, stop the server, create a sample `draft.txt` and run `"$cli" run "$wasm" --mount ./draft.txt:notes/draft.txt` in the same shell. Save a change to `notes/draft.txt` in Notes. Reloading restores the original local file.

The [parallel test](../../tests/browser/parallel.mjs) checks text input, clipboard isolation and reset across three browser sessions.
