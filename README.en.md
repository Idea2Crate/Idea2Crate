# Idea2Crate

[![CI](https://img.shields.io/github/actions/workflow/status/Idea2Crate/Idea2Crate/ci.yml?branch=main&label=CI)](https://github.com/Idea2Crate/Idea2Crate/actions/workflows/ci.yml) [![License: MIT](https://img.shields.io/github/license/Idea2Crate/Idea2Crate)](LICENSE) [![Rust 1.101.0+](https://img.shields.io/badge/Rust-1.101.0%2B-b7410e?logo=rust)](Cargo.toml) [![CLI for Apple silicon and Linux x64](https://img.shields.io/badge/CLI-macOS%20arm64%20%7C%20Linux%20x64-2563eb)](https://github.com/Idea2Crate/Idea2Crate/releases)

[简体中文](README.md) · [Live demo](https://idea2crate.github.io/Idea2Crate/examples/notes/) · [Download CLI](https://github.com/Idea2Crate/Idea2Crate/releases) · [Quick start](crates/idea2crate-virtual-desktop/docs/quick-start.en.md) · [Parallel tests](tests/browser/parallel.mjs)

**Turn your egui app into a live demo you can share with a link.** A single Virtual Desktop server can run independent browser sessions for parallel tests.

| [Share a file](https://idea2crate.github.io/Idea2Crate/examples/notes/) | [Copy text from a pin](https://idea2crate.github.io/Snip2Pin/) |
| :---: | :---: |
| [![A cycling route saved in Notes with the same trip.txt selected in Files](https://idea2crate.github.io/assets/virtual-desktop/v1/desktop.en.webp)](https://idea2crate.github.io/assets/virtual-desktop/v1/desktop.en.webp) | [![Two lines selected in a Snip2Pin capture and pasted into a checklist in Notes](https://idea2crate.github.io/assets/virtual-desktop/v1/snip2pin.en.webp)](https://idea2crate.github.io/assets/virtual-desktop/v1/snip2pin.en.webp) |

[Demo images](https://idea2crate.github.io/assets/) are hosted separately. App icons are built from SVG and ship with the archive for offline use.
| Type a few lines in Notes and choose **Save as…** to save `trip.txt`. Open Files from the Dock and double-click the file to reopen it. | Open Notes from the Dock and type two tasks. Capture both lines with Snip2Pin. Right-click the pin, choose **Other actions → Copy Text from Image**, then paste into Notes. |

Click a heading to try the demo or an image to enlarge it. Both demos use fictional data. Each tab has its own files and clipboard. Reloading clears changes and temporary installations.

## Run locally

Running packaged apps requires no Rust installation. Download the [release archive](https://github.com/Idea2Crate/Idea2Crate/releases) for a Mac with Apple silicon or Linux x86-64 and its matching `.sha256` file. Replace `ARCHIVE` with the full file name. Stop if verification fails.

```sh
shasum -a 256 -c ARCHIVE.sha256 && tar -xzf ARCHIVE
```

On macOS the CLI is self-signed and has no Apple notarization. Before running it, check the signature and certificate fingerprint against the bundled `SECURITY.md` or the [security report for your release](docs/releases/).

```sh
cd virtual-desktop
./bin/i2app run --open notes -p 0 --no-system-clipboard
```

Open the printed loopback URL. Only run trusted apps because they share an origin with the desktop. Press Ctrl+C in the terminal to stop the server.

## Choose which apps open

Both `run` and `export-site` start each positional app. Each `--no-open` adds the next package for later use. Use `--open` to launch a built-in app. With no apps specified, the desktop starts with all windows closed.

```sh
./bin/i2app run a.i2app b.i2app --no-open c.i2app --no-open d.i2app
./bin/i2app export-site --open notes --no-system-clipboard -o site
```

The first command opens A and B, leaving C and D in the Dock. The second exports the full desktop with Notes open. A single package exports as a standalone app by default. Add `--desktop` to keep the Dock. Serve the [exported directory](crates/idea2crate-virtual-desktop/docs/static-site.en.md) over HTTPS or loopback HTTP.

## Run tests in parallel

Give each task a separate Playwright `BrowserContext` and use `--no-system-clipboard` to keep each clipboard inside its page. Try the [two-session example](crates/idea2crate-virtual-desktop/docs/quick-start.en.md#run-tests-in-parallel). The [full test](tests/browser/parallel.mjs) cuts and pastes different text in three sessions, then resets one and checks the other two. Verify native windows, permissions and global shortcuts on each target OS.

## Build your app

| Task | Guide |
| --- | --- |
| Match the bundled Wasm standard library to your compiler | [Rust compatibility table](https://idea2crate.github.io/Idea2Crate/#rust) · Run `i2app sysroot list` locally |
| Build and package an egui app | [Quick start](crates/idea2crate-virtual-desktop/docs/quick-start.en.md#bring-an-egui-app) |
| Share a native and browser app factory | [Notes example](examples/notes/README.en.md) |
| Find controls, send input and check results | [Browser client](crates/idea2crate-virtual-desktop/docs/overview.en.md#browser-tests) |

Current source uses Rust 1.101.0 and egui/eframe 0.38.1. Upgrade the SDK and your app together so both use the same egui types. For a released CLI, use the guide at its Git tag.

The [integration skill](skills/idea2crate-virtual-desktop/SKILL.md) covers these steps. Invoke the [repository setup skill](skills/idea2crate-repo-setup/SKILL.md) explicitly to create or revise project rules. Projects own their instructions and CI.

[Development guide](docs/project.md) · [Contributing](CONTRIBUTING.md) · [Report an issue](https://github.com/Idea2Crate/Idea2Crate/issues) · [License](LICENSE)
