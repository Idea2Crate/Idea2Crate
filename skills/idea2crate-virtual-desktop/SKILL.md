---
name: idea2crate-virtual-desktop
description: Integrate or update idea2crate-virtual-desktop for browser demos and agent-driven UI tests of existing egui apps.
---

Read the consuming project's instructions and identify its existing eframe
factory, native entry point, web entry point, and platform adapters. Read
`crates/idea2crate-virtual-desktop/docs/quick-start.md` in
[Idea2Crate/Idea2Crate](https://github.com/Idea2Crate/Idea2Crate) at the revision
selected by the project. Read `docs/project.md` at the same revision when working
on the Virtual Desktop host, CLI, or bundled applications.

Pin the launcher, macro and CLI to the same published commit for public demos.
Update the manifest, lockfile and target-specific CI digest together. Check
the archive against its checksum file and any signature against the release's
security report before running `i2app --version`.

## Share the application entry

- Use one ordinary eframe `AppCreator` and one initialization flow for both
  native and browser hosts. Keep the constructor, shared UI, and business logic
  free of WASM or Virtual Desktop checks, including `cfg` branches and runtime probes.
  Let the host select platform capabilities. Keep target-specific wiring in the
  entry point and platform code in the consumer's existing adapters. If the
  project uses `platform/<name>/`, put each adapter in its platform directory
  and keep shared code with the feature it implements.
- Build the eframe app for `wasm32-unknown-unknown`. If it uses `std::fs` or
  `std::thread`, prepare the matching Virtual Desktop sysroot and pass
  `--config "$(i2app cargo-config)"` to `cargo build`. Keep those calls in the
  shared app code. The desktop runs each application's UI in its own Worker.
  Keep long-running work on Rust background threads for responsive app windows.
  The quick start documents the supported filesystem and thread operations.
- Pass the raw WASM to `i2app run`, `pack`, or `export-site`. Use `run --mount`
  for live files and `pack --copy` or `export-site --copy` for distributable
  files. Mount at the same relative paths the app already reads.
- Keep OS operations behind the app's existing platform seam. Use standard
  egui deferred viewports for windows and `desktop::tooltip(&response, text)`
  for hints. Fix chrome, spacing, stacking, input and focus in Virtual Desktop.
  Never add browser-only drawing, hit regions or focus state to app code.
- Do not add Virtual Desktop-specific host branches, adapters, or registrations to
  enable a platform feature. Standard egui menus and status UI use the shared
  application code. If native menus, menu bar items, or tray icons would require
  a separate Virtual Desktop integration, verify them on the native platform.

## Test in the browser desktop

Use [Semantic Versioning 2.0.0](https://semver.org/) for the host and application
release versions. Mark early releases with a prerelease suffix such as
`-alpha.1`. The desktop protocol and package format have independent
compatibility versions.

- Rebuild the WASM app at the CLI's revision. Open the URL from `i2app run`.
- In a small child, check full hints, click-through and stationary hover
  when covered or closed. For capture, open a second app and test cancellation
  and completion with a visible hint. Check native stacking separately.
- Use disposable data and `new VirtualDesktopPage(page)` from the build's
  `/client.mjs`. Give each agent its own `BrowserContext`. Run concurrent
  builds with separate `i2app run -p 0` processes.
- Package apps with a name and icon. Reopen them via the desktop icon or
  `<app name> in Dock`. The same flow applies to Notes and System Settings.
- Use the simulated desktop for fast development checks. Verify final behavior
  on a virtual machine or physical device for each supported platform, including
  the native window manager and the OS permissions and services the app uses.

## Virtual Desktop compatibility exceptions

If an existing incompatibility blocks the application from building, starting,
or running in the browser, obtain explicit human approval before adding a
temporary downstream workaround. Explain the exact operation, the compatibility
gap, and the smallest proposed workaround, then wait for approval of that
specific change. A workaround may skip the unsupported operation in the
browser. Do not use it to build a Virtual Desktop-specific implementation of the feature.

Keep approved special cases in the host or adapter. Record the behavior, reason,
affected path, and removal condition in the consuming project's documentation.
When the operation can use the shared path, verify it in the affected hosts
and remove the workaround and its active exception entry.
