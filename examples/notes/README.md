# Run an egui app on Virtual Desktop

Prepare the [Virtual Desktop sysroot](../../crates/idea2crate-virtual-desktop/docs/quick-start.md#用标准库读写挂载文件),
then run from the repository root:

```sh
cargo install --locked --bin wasm-bindgen wasm-bindgen-cli --version '=0.2.130'
cargo build --release --locked -p idea2crate-virtual-desktop --features cli --bin i2app
cargo build --release --locked -p virtual-desktop-notes --target wasm32-unknown-unknown \
  --config "$(./target/release/i2app cargo-config)"
./target/release/i2app pack target/wasm32-unknown-unknown/release/virtual-desktop-notes.wasm \
  --app-id org.idea2crate.notes --name Notes --app-version 0.1.0 \
  --icon examples/notes/icon.png -c examples/notes/example.txt:example.txt \
  -o target/web/notes.i2app
./target/release/i2app run target/web/notes.i2app
```

Open the loopback URL printed by the command, then open Notes from the desktop
or Dock. Copy only `notes.i2app` and the CLI to another machine to serve the
same build.

- `src/app.rs` shares its document windows, file selection interface and
  `std::fs` calls across targets. **New** opens a blank document in a separate
  window. **Save as…** names an untitled document. After opening or saving a
  file, the title uses its file name and **Save** updates that file.
- **Open…** opens the virtual desktop's file chooser in the demo and the
  operating system's chooser in the native app. The package includes `example.txt`.
- In the virtual desktop, double-click a text file in Files to open it in Notes.
  The launcher delivers its workspace path through egui's file input.
- `src/main.rs` defines one `create_app()` for both targets. The native entry passes it
  to `eframe::run_native`. The Virtual Desktop attribute exports `start()` for WASM.
- `Cargo.toml` enables the Virtual Desktop dependency on WASM only.

To run the same Notes app in a native window, use `cargo run --release --locked -p virtual-desktop-notes`.

Build-time prerequisites are Rust, the `wasm32-unknown-unknown` target and the
matching `wasm-bindgen` tool. The server indexes the bundle at startup and
streams requested files from disk. Native services remain the project's responsibility.

To try a filesystem-backed draft in the browser, prepare the
[Virtual Desktop sysroot](../../crates/idea2crate-virtual-desktop/docs/quick-start.md#用标准库读写挂载文件)
and put a text file at `draft.txt` in the repository root. Then run:

```sh
cargo build --release --locked -p virtual-desktop-notes --target wasm32-unknown-unknown \
  --config "$(./target/release/i2app cargo-config)"
./target/release/i2app run target/wasm32-unknown-unknown/release/virtual-desktop-notes.wasm \
  --mount ./draft.txt:notes/draft.txt
```

Choose `notes/draft.txt` with **Open…**, then **Save** to write changes
inside this instance. Reloading restores the mounted file's initial contents.

See the [quick start](../../crates/idea2crate-virtual-desktop/docs/quick-start.md) for using
the command from another project.
