# Shared tools and skills development

Canonical repository: <https://github.com/Idea2Crate/Idea2Crate>.
This repository contains reusable tools, skills and templates. It is not a
central policy service. Repository setup skills are explicitly invoked.

- `skills/idea2crate-repo-setup/`: the entry point, invocation metadata, baseline
  asset and license needed to create or update a project's development setup.
- `skills/idea2crate-virtual-desktop/`: guidance for sharing application
  initialization and handling Virtual Desktop compatibility exceptions.
- [`crates/idea2crate-virtual-desktop/`](../crates/idea2crate-virtual-desktop/): reusable egui observations, browser clipboard/reset,
  virtual desktop, optional Web launcher and CLI.
- `crates/idea2crate-virtual-desktop-macros/`: the launcher attribute that exports the browser
  entry from an eframe App factory.
- `crates/idea2crate-file-dialog/`: a shared Open/Save interface and directory
  listing backed by `std::fs`. Its `src/platform/` adapters own native and browser
  choosers and wake the right viewport when a file job completes.
- `crates/idea2crate-ui/`: shared localized labels and accessibility identifiers
  for bundled Rust apps. The browser shell keeps its labels in `i18n.mjs`.
- `examples/notes/`: a plain-text editor that shares its UI, file picker and
  file operations between native and WASM.
- [`apps/system-settings/`](../apps/system-settings/): an independently packaged UI for the desktop settings API.
- `apps/desktop-tools/`: independent Task Manager, App Manager and Files packages.
- `tests/browser/`: end-to-end coverage through the actual CLI and packaged
  applications. `fixtures/startup-failure/` checks constructor errors and nested
  JS module packaging.
- `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`: the Rust workspace and its
  reproducible development toolchain; this workspace has no application dependency.
- `AGENTS.md`: this repository's own instructions, independently maintained.
- `.pre-commit-config.yaml`: this repository's checks, not an exported profile.
- `hooks/check_secrets.py`: a local credential-pattern guard. It complements
  GitHub secret scanning and push protection, not a complete secret scanner.
- `tests/test_secrets.py`: the existing observable credential rejection check.

Keep installed skills self-contained: their references and assets must live
inside the skill directory. Do not introduce a dependency on a sibling checkout,
consumer list or privileged service. The setup skill uses a template as advice,
then adapts the result to the target repository. It must not silently reconfigure
branch protections or change the user's existing hooks.

Use the pinned Rust toolchain, Node.js 24, Python 3.11+ and pre-commit 4.7.0 for
development. Install the local hooks with
`pre-commit install`, then run `pre-commit run --all-files`. If another tool owns
`core.hooksPath`, use its supported integration; preserve security and LFS hooks.
CI runs these checks in one Ubuntu `verify` job, which is required for merging.
The credential guard itself uses Python 3.9+ and the standard library.

## Virtual Desktop architecture

Paths in this table start at `crates/idea2crate-virtual-desktop/`.

| Path | Ownership |
| --- | --- |
| [`src/observe.rs`](../crates/idea2crate-virtual-desktop/src/observe.rs), [`src/desktop.rs`](../crates/idea2crate-virtual-desktop/src/desktop.rs) | Shared egui observations, session state and desktop operations. |
| [`src/platform/`](../crates/idea2crate-virtual-desktop/src/platform/) | Selects local or browser handling for capture, clipboard writes and pointer input. The local backend reads the egui canvas. |
| [`src/platform/browser/`](../crates/idea2crate-virtual-desktop/src/platform/browser/) | Browser launcher, bridge, viewport handling and window composition. The crate exposes browser APIs through `web`. |
| [`src/platform/browser/assets/`](../crates/idea2crate-virtual-desktop/src/platform/browser/assets/), [`src/platform/browser/sysroot/`](../crates/idea2crate-virtual-desktop/src/platform/browser/sysroot/) | Shipped HTML and JavaScript, plus the Wasm implementations behind Rust's `std::fs` and `std::thread`. The supported build script is [`sysroot/build.py`](../crates/idea2crate-virtual-desktop/sysroot/build.py). |
| [`src/bin/i2app/`](../crates/idea2crate-virtual-desktop/src/bin/i2app/) | CLI dispatch and shared assets. `package/` builds and reads bundles, `serve/` serves the desktop and its apps on one HTTP listener, and `site/` exports standalone app pages. |

`workspace-capture.mjs` owns capture permissions, frame collection and composition for each workspace. It shares RGBA validation with guest icons.

The CLI maps browser source assets to public paths such as `/client.mjs` and
`/launch.mjs`. Keep these URLs and linked JS module paths stable when moving sources.
System Settings, Task Manager, App Manager and Files use the permission-gated
desktop API from their own installable packages. Files and the file chooser
share directory enumeration. The virtual desktop owns the chooser and requests
directory entries from each app's filesystem. Native windows use the operating
system dialog through rfd. Standalone Web exports use the shared egui fallback.
To open a file from Files, the desktop sends the selected
workspace path to Notes as egui file input. Notes opens it using standard Rust I/O.
The desktop document owns the writable workspace, clipboard and window composition. Each
app runs its Rust UI on a dedicated Worker and draws into an OffscreenCanvas
transferred from the desktop. The page owns browser input and monitors each
app for stalls. App Workers schedule frames on demand.
The desktop background canvas renders the wallpaper and shortcuts. Captures
read that same surface and composite visible app windows in desktop stacking order.
Package and command-line mounts use app-local copy-on-write. The threaded
standard library starts with a manifest of mount paths and sizes. Reads on an
app's UI Worker or a Rust background thread fetch only the requested byte
ranges while the desktop and other apps keep responding.
The HTTP host reads live file sizes when it serves a mount manifest. Each
desktop page reuses its app manifests, icons and cached ranges of packaged files.
A page reload requests fresh metadata and resource URLs. Live file contents
are read without HTTP caching.
The `apps/` directory next to a built `i2app` executable contains preinstallable
packages. The workspace's `apps/` directory contains application source.

## Build and test Virtual Desktop

Root `cargo build` selects the Virtual Desktop library through `default-members`.
Build the independent apps, demos and browser fixture explicitly with `-p`, or
include them with `--workspace`. They share the workspace lockfile.

Rust hooks run formatting, WASM Clippy and native CLI Clippy.
`i2app run` serves the desktop and its apps from one origin on one port.
The HTTP file handler accepts GET and HEAD and streams requested byte ranges
from stored ZIP entries or read-only mount handles. The access log goes to
stderr. The desktop page manages app windows, runtime file changes and locally
installed packages in the browser. A browser reload resets that page state and
uses fresh resource URLs. App scripts use the browser cache, and the page reuses
each app's compiled WASM module when it starts a new Worker.
Local package installation uses a Service Worker on HTTPS or loopback. Run
trusted packages because apps and the desktop share an origin.
CI builds the Virtual Desktop CLI and WASM fixtures in release mode. It passes the raw WASM to
`pack`, which uses the matching official `wasm-bindgen` to generate bindings in
a temporary directory and writes one `.i2app` file per app. The browser suite
serves those bundles with `run` in an isolated directory without build tools.
It also runs raw WASM with `wasm-bindgen` available to cover the
local development entry point. It exports prebuilt bundles with no build tools
and opens the static desktop under a URL prefix to verify relative asset loading.
The installable desktop regression drops a package into the shell, launches
Notes and System Settings on the same origin, and verifies
appearance changes and manually installed packages reset on reload.
Run the repository browser suite with `npm test --prefix tests/browser` after
building those artifacts in `target/`. Keep test harness code and fixtures in
`tests/browser/` and check the shipped assets with `cargo package --list -p idea2crate-virtual-desktop`.
Run the main suite with the ordinary Cargo WASM fixtures first. Build Notes with
the [Virtual Desktop sysroot](../crates/idea2crate-virtual-desktop/docs/quick-start.md#用标准库读写挂载文件)
for the separate file I/O check. From the repository root, run
`node tests/browser/stdlib-fs.mjs target/release/i2app target/wasm32-unknown-unknown/release/virtual-desktop-notes.wasm`
to verify `std::fs` across live, packaged and exported mounts and verify isolation on the static site.
With the threaded Notes and Files bundles installed in the CLI's adjacent `apps/`
directory, run `node tests/browser/shared-files.mjs URL` against `i2app run` to check
cross-app file opening, Notes windows, vertical resizing, tab isolation, refresh
and the absence of HTTP file writes.
Desktop windows and standalone pages reuse the same App factory, observation
protocol and viewport rendering.

Attach text hints with `desktop::tooltip(&response, text)`. The host paints
child hints on the desktop with egui so a narrow child cannot clip the label.
Use egui deferred viewports for independent overlays. The host honors
`ViewportBuilder::with_mouse_passthrough` and `ViewportCommand::MousePassthrough`.
An `X11WindowType::Tooltip` viewport with explicit position and size is presented
as a tooltip on the desktop, outside the owner's clip. Set `with_active(false)`
and enable pointer passthrough for a non-interactive hint.
Build and run commands live in the crate's [quick start](../crates/idea2crate-virtual-desktop/docs/quick-start.md).
Keep the browser library independent of consumers, including their manifests,
native services and build commands. Dependents select their own compatible egui
source. Do not rely on a consuming workspace to enable required Cargo features.

## Virtual Desktop documentation and Wiki

Keep the guides in the crate directory and review interface and documentation
updates in the same pull request. The GitHub Wiki home template is
[`docs/wiki/Home.md`](wiki/Home.md). Copy its links to the Wiki when updating a
release. The home page points to these guides and examples:

- **Quick start.** Build, run and integrate an existing egui app in the
  [quick start](../crates/idea2crate-virtual-desktop/docs/quick-start.md).
- **Packaging and hosting.** Find `pack`, `run`, file mounts and publishing in
  the quick start, and the exported files and bootstrap order in the
  [static site layout](../crates/idea2crate-virtual-desktop/docs/static-site.md).
- **Agent UI testing.** Find the browser client, snapshot protocol and reset
  behavior in the [crate README](../crates/idea2crate-virtual-desktop/README.md), with
  a browser demo in [Notes](../examples/notes/).
- **Compatibility.** Link to the supported desktop APIs in the quick start.
  Distinguish browser simulations from behavior verified on a native machine.

## Virtual Desktop release

Review the release diff through a PR. Keep the launcher, macro, lockfile,
quick start, site links and versioned release notes in sync. The
`Virtual Desktop archives` workflow checks both downloads, the bundled apps,
licenses, Rust sysroots and the CLI version without using release credentials.
PRs and local builds use an ad-hoc macOS signature for testing.

For an authorized release, dispatch that workflow on the reviewed `main`
commit. Confirm the run SHA before approving the `release` environment.
Only the macOS signing step reads `MACOS_SELF_SIGNED_P12_BASE64` and
`MACOS_SELF_SIGNED_P12_PASSWORD`, the encrypted PKCS#12 and its password.
Keep both in the environment restricted to the main branch and a required
reviewer. A missing or mismatched identity must stop the release. A planned
rotation requires a reviewed fingerprint change and release notes.

Download `i2app-linux-x64` and `i2app-macos-arm64` from the same successful run.
Exclude the intermediate `-candidate` artifact. Check each archive against
its checksum, extract it on the target system, run `bin/i2app --version` and
verify the macOS executable using
`bash scripts/sign-virtual-desktop-macos.sh --verify PATH_TO_I2APP`.
Publish the two archives and both checksum files at that exact commit, then
check the public downloads, Notes demo and release links. Never replace
files on a published version.

For local packaging, use an empty output directory.

```sh
bash scripts/build-virtual-desktop.sh archive target/virtual-desktop-archives
```

The `Virtual Desktop Pages` workflow builds the public landing page and Notes
from the same source. Pull requests build an artifact. A successful build from
`main` can deploy to the `github-pages` environment. To preview that artifact
locally, build with the `pages` mode and serve it at an HTTP loopback address.

## Virtual Desktop package rehearsal

The launcher and its macro are released as a matching pair. For a local
first-release rehearsal, use a disposable workspace copy and set
`publish = ["crates-io"]` in both crate manifests there. Package them together
so Cargo can resolve the unpublished macro using its temporary registry. The
offline verifier can report `no hash listed` for that macro. Verify the
extracted packages as described below.

```sh
cargo package --locked --no-verify -p idea2crate-virtual-desktop -p idea2crate-virtual-desktop-macros
```

Extract both files from `target/package/` and verify the licenses and browser
assets. In the extracted library and an independent consumer, set a temporary
`[patch.crates-io]` path to the extracted macro. Run
`cargo update -p idea2crate-virtual-desktop-macros` in the extracted library, then
`cargo build --locked --features cli --bin i2app`.

In the consumer, enable `launcher` on the extracted library. Build WASM and
check that the native binary still compiles with the same `AppCreator`.
Package the WASM with the extracted CLI. Verify that the application responds
to input both through `run` and after `export-site` under a URL prefix.
Both crates remain unpublished until explicitly approved.

## Skill validation

For a new or changed skill, run your agent's bundled skill validator and
check its guidance against realistic requests for that skill. For Virtual Desktop
integration, cover a shared factory and a compatibility exception. For repository
setup, cover a new project, an existing project, and ordinary coding.
Documentation and template edits do not need new unit tests.

Use a short `codex/` branch and a PR. A human explicitly approves the final
checked diff of each PR here, in chat or GitHub. Later edits require approval
again. Do not publish a package or create a release unless explicitly requested.
