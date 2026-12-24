# Idea2Crate

[简体中文](README.md) · [Open the desktop](https://idea2crate.github.io/Idea2Crate/examples/notes/) · [Download Virtual Desktop](https://github.com/Idea2Crate/Idea2Crate/releases) · [Integration guide](crates/idea2crate-virtual-desktop/docs/quick-start.md)

**Virtual Desktop lets egui apps share a desktop and files in the browser.** Develop locally with `i2app run` and publish the same desktop to a static site with `i2app export-site`.

## Try Notes and Files

1. Open the desktop. Notes starts automatically. Type a few lines and use **Save as…** to save `trip.txt`.
2. Open Files from the Dock and double-click `trip.txt` to open it in Notes.
3. Open a second tab for a separate workspace. Reloading the original tab clears its edits and temporary installations.

[![The running desktop with a fictional cycling route saved in Notes and the same trip.txt selected in Files](site/desktop.webp)](https://idea2crate.github.io/Idea2Crate/examples/notes/)

Try capturing text from Notes in the [Snip2Pin demo](https://idea2crate.github.io/Snip2Pin/) to see cross-app screenshots and text recognition.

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

Use the launcher, macro and CLI from the same release. Follow the [Notes example](examples/notes/) to reuse the native eframe app factory and keep OS services in platform adapters. Match the Rust WebAssembly standard libraries in the archive and the `wasm-bindgen` version in your lockfile.

Use `i2app run` for development and `i2app pack` to create a bundle. Run `i2app export-site --open notes --no-system-clipboard -o site` to publish the full desktop. To include an app, use `i2app export-site --desktop app.i2app --no-system-clipboard -o site`. A single input without desktop options opens as a standalone page. Serve the output directory over HTTPS or loopback HTTP.

Both `run` and `export-site` start each positional app. In `i2app run a.i2app b.i2app --no-open c.i2app --no-open d.i2app`, only A and B start. Each `--no-open` adds one package for later use. Use `--open notes` to launch the built-in Notes app. With no apps specified, the desktop opens with all apps closed.

The [browser client](crates/idea2crate-virtual-desktop/) drives real input in an isolated browser context. Validate native behavior on each supported OS.

The [integration skill](skills/idea2crate-virtual-desktop/SKILL.md) covers these steps. Invoke the [repository setup skill](skills/idea2crate-repo-setup/SKILL.md) explicitly to create or revise project rules. Projects own their instructions and CI.

[Development guide](docs/project.md) · [Contributing](CONTRIBUTING.md) · [Report an issue](https://github.com/Idea2Crate/Idea2Crate/issues) · [License](LICENSE)
