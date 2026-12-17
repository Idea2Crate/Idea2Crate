# Idea2Crate

[简体中文](README.md) · [Open the desktop](https://idea2crate.github.io/Idea2Crate/examples/notes/) · [Download Virtual Desktop 1.0.0-alpha.4](https://github.com/Idea2Crate/Idea2Crate/releases/tag/v1.0.0-alpha.4)

Virtual Desktop runs egui apps in a browser. Open Notes from the Dock, save a document, then open it in Files. Each tab has a separate workspace. Reloading clears edits and temporary app installations. [Snip2Pin](https://github.com/Idea2Crate/Snip2Pin) has its own [browser demo](https://idea2crate.github.io/Snip2Pin/).

## Run locally

Download the Apple Silicon macOS or x86-64 Linux archive and its matching `.sha256` file. Replace `ARCHIVE` with the file name and stop if verification fails.

```sh
shasum -a 256 -c ARCHIVE.sha256
tar -xzf ARCHIVE
cd virtual-desktop
./bin/i2app run -p 0 --no-system-clipboard
```

Open the printed loopback address. Only run trusted apps. They share an origin with the desktop. The Apple Silicon CLI uses a dedicated self-signed certificate and has no Apple notarization. See the [security report](docs/releases/1.0.0-alpha.4-security.md) for its fingerprint.

## Bring an egui app

Use the launcher, macro and CLI from the same release. Start with the [Notes example](examples/notes/) and the [integration guide](crates/idea2crate-virtual-desktop/docs/quick-start.md). Reuse the native eframe app factory and keep OS services in platform adapters. The release includes the Rust 1.99.0 WebAssembly standard libraries. Raw WASM packaging needs `wasm-bindgen` 0.2.130.

Use `i2app run` for development and `i2app pack` to create a bundle. Run `i2app export-site --no-system-clipboard -o site` to publish the full desktop. To include an app, use `i2app export-site --desktop app.i2app --no-system-clipboard -o site`. A single input without desktop options opens as a standalone page. Serve the output directory over HTTPS or loopback HTTP.

When built from this source tree, both commands launch every positional app on the desktop. In `i2app run a.i2app b.i2app --no-open c.i2app --no-open d.i2app`, only A and B start. Each `--no-open` adds one package for later use. Use `--open notes` to launch a built-in app. Running without arguments leaves all apps closed. The alpha.4 download predates these options.

The [browser client](crates/idea2crate-virtual-desktop/) drives real input in an isolated browser context. Validate native behavior on each supported OS.

The [integration skill](skills/idea2crate-virtual-desktop/SKILL.md) covers these steps. Invoke the [repository setup skill](skills/idea2crate-repo-setup/SKILL.md) explicitly to create or revise project rules. Projects own their instructions and CI.

[Development guide](docs/project.md) · [Contributing](CONTRIBUTING.md) · [Report an issue](https://github.com/Idea2Crate/Idea2Crate/issues) · [License](LICENSE)
