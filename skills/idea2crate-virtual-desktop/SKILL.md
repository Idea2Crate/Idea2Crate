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

Before changing versions, identify the published commit and the CLI target.
Check the archive checksum before running the CLI. For signed releases, verify
the identity against that release's security report. Match the launcher and
macro to the same commit as the CLI. Update the consumer manifest, lockfile
and CI download digest together, then check `i2app --version`. Avoid copying a
digest between targets or using a PR build in a public demo.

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
- Keep capture and other OS operations behind the app's existing platform seam.
- To exercise capture across windows, open a separate application in the
  installable desktop. Keep desktop decoration in the host.
- Preserve shared egui and viewport behavior. Virtual Desktop owns simulated window
  chrome, including borders, shadows, and system focus appearance. Fix missing
  chrome in Virtual Desktop. Do not add browser-only drawing, spacing, hit regions, or
  focus state to the application, including its web entry point or host adapter.
  Attach text hints with `desktop::tooltip(&response, text)`.
  Use standard egui deferred viewports for independent secondary windows and tools.
  Virtual Desktop handles their stacking and input.
- With a small child, check that the whole hint is visible, clicks reach the
  window underneath and covering or closing the control ends a stationary hover.
  Check cancellation and completed capture with a hint already visible. Test
  native window ordering separately on the affected desktop.
- Do not add Virtual Desktop-specific host branches, adapters, or registrations to
  enable a platform feature. Standard egui menus and status UI use the shared
  application code. If native menus, menu bar items, or tray icons would require
  a separate Virtual Desktop integration, verify them on the native platform.

## Test in the browser desktop

Use [Semantic Versioning 2.0.0](https://semver.org/) for the host and application
release versions. Mark early releases with a prerelease suffix such as
`-alpha.1`. The desktop protocol and package format have independent
compatibility versions.

- Rebuild the WASM app with the same Virtual Desktop revision as the CLI
  and start it with `i2app run`. The printed URL
  opens the app in the generic virtual desktop. Exercise OS-specific UI on
  the relevant native platform.
- Use `VirtualDesktopPage` from the served `/client.mjs` of the tested build.
  Use a `BrowserContext` per agent for the same build. Run separate `i2app`
  processes with `-p 0` to test different builds concurrently.
- Use disposable data and `new VirtualDesktopPage(page)` for desktop icons and app
  controls. Reopen an app from its desktop icon or Dock entry. The Dock entries
  are observable as `<app name> in Dock`. Declare the app name and icon when
  packaging an installable app. Notes and System Settings use the
  same packaging and installation flow as other apps.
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
