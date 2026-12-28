# Idea2Crate

[简体中文](README.md) · [Desktop](https://idea2crate.github.io/Idea2Crate/examples/notes/) · [Download CLI](https://github.com/Idea2Crate/Idea2Crate/releases) · [Quick start](crates/idea2crate-virtual-desktop/docs/quick-start.md)

**Virtual Desktop lets egui apps share a desktop and files in the browser.** Develop locally with `i2app run` and publish the same desktop to a static site with `i2app export-site`.

| [Share a file](https://idea2crate.github.io/Idea2Crate/examples/notes/) | [Copy text from a pin](https://idea2crate.github.io/Snip2Pin/) |
| :---: | :---: |
| [![A cycling route saved in Notes with the same trip.txt selected in Files](site/desktop.webp)](site/desktop.webp) | [![Two lines selected in a Snip2Pin capture and pasted into a checklist in Notes](docs/images/snip2pin.webp)](docs/images/snip2pin.webp) |

- Notes opens automatically. Type a few lines and use **Save as…** to save `trip.txt`. Open Files from the Dock and double-click the file to reopen it in Notes.
- In the Snip2Pin demo, open Notes from the Dock and type two tasks. Capture both lines with Snip2Pin. Right-click the pin, choose **Other actions → Copy Text from Image**, then paste into Notes.

Click a heading to try the demo or an image to enlarge it. Both screenshots use fictional data. Each tab has its own desktop. Reloading clears file changes and temporary installations.

## Run locally

Download the Apple Silicon macOS or x86-64 Linux archive and its matching `.sha256` file. Replace `ARCHIVE` with the file name and stop if verification fails.

```sh
shasum -a 256 -c ARCHIVE.sha256
tar -xzf ARCHIVE
cd virtual-desktop
./bin/i2app run --open notes -p 0 --no-system-clipboard
```

Open the printed loopback address. The clipboard stays inside the page. Only run trusted apps because they share an origin with the desktop. The Apple Silicon CLI is self-signed and has no Apple notarization. Check its signature and fingerprint against the bundled `SECURITY.md` or the [security report for your release](docs/releases/).

## Bring an egui app

Use the launcher, macro and CLI from the same release or source revision. Current source requires Rust 1.101.0 or later and egui/eframe 0.38.1. Update the SDK and your app together so both use the same egui types. Follow the [Notes example](examples/notes/) to reuse the native eframe app factory and keep OS services in platform adapters. Match `wasm-bindgen` to your lockfile.

Running packaged apps needs no Rust installation. To compile with the bundled Wasm standard library, find your CLI in the [Rust compatibility table](https://idea2crate.github.io/Idea2Crate/#rust). In a build from current source, `i2app sysroot list` shows the active compiler and both library variants. Add `--json` for scripts. The full compiler commit must match. Select the same installed toolchain for both `i2app cargo-config` and Cargo.

Use `i2app run` for development and `i2app pack` to create a bundle. Run `i2app export-site --open notes --no-system-clipboard -o site` to publish the full desktop. To include an app, use `i2app export-site --desktop app.i2app --no-system-clipboard -o site`. A single input without desktop options opens as a standalone page. Serve the output directory over HTTPS or loopback HTTP.

Both `run` and `export-site` start each positional app. In `i2app run a.i2app b.i2app --no-open c.i2app --no-open d.i2app`, only A and B start. Each `--no-open` adds one package for later use. Use `--open notes` to launch the built-in Notes app. With no apps specified, the desktop opens with all apps closed.

The [browser client](crates/idea2crate-virtual-desktop/) drives real input in an isolated browser context. Validate native behavior on each supported OS.

The [integration skill](skills/idea2crate-virtual-desktop/SKILL.md) covers these steps. Invoke the [repository setup skill](skills/idea2crate-repo-setup/SKILL.md) explicitly to create or revise project rules. Projects own their instructions and CI.

[Development guide](docs/project.md) · [Contributing](CONTRIBUTING.md) · [Report an issue](https://github.com/Idea2Crate/Idea2Crate/issues) · [License](LICENSE)
