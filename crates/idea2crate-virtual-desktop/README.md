# Idea2Crate Virtual Desktop

Launch an egui App in the browser and test it using normal mouse and keyboard
input. People and agents use the same Rust UI in isolated browser contexts,
without Computer Use. The application owns native-service adapters.

Maintained in [Idea2Crate/Idea2Crate](https://github.com/Idea2Crate/Idea2Crate).
The `idea2crate-virtual-desktop` library provides the `i2app` CLI. The project has its own demos,
browser client and regression tests. The library has no application or editor
dependency and is not published to crates.io.

Start with the [Quick Start / 快速接入](docs/quick-start.md).
The source repository has a Notes example in `examples/notes/`.
Virtual Desktop requires Rust 1.95 or newer and egui/eframe 0.37.

## Who uses it, and why?

| Use case | What Virtual Desktop adds | What the application keeps |
| --- | --- | --- |
| Share a public interactive demo | Inspectable UI, instance-local clipboard, optional reset | Existing Rust UI and generated/sample data |
| Parallel agent regression tests | Semantic observations and a browser client; a separate BrowserContext per worker | Business logic and ordinary UI event handling |
| Test forms, editors and custom canvases | Names, roles, values, checkbox/radio/slider/focus states and window scope | Standard widgets; accessible names for custom drawing |
| Demonstrate a multi-window tool | Canvas windows with their own egui viewport identity and input | Standard egui windows and `show_viewport_deferred` callbacks |

The crate has three responsibilities:

1. **Observation:** discover the actual egui accessibility output automatically.
   No per-frame registration or business-state mirror is needed for standard UI.
2. **Test environment:** keep clipboard data in memory and coordinate an optional
   application reset. Fixtures, asynchronous services and native I/O remain app-owned.
3. **Virtual desktop:** run the web app in a movable, resizable browser window so
   tests can exercise changes to the available space.

## Serve your app

Build the WASM library with Cargo and pass it to `pack`. The command uses the
matching official `wasm-bindgen` on PATH to generate bindings and assemble the bundle.

```sh
cargo build --release --lib --target wasm32-unknown-unknown
i2app pack target/wasm32-unknown-unknown/release/my_app.wasm -o target/my_app.i2app
i2app run target/my_app.i2app
```

Open the loopback URL printed by the command. The bundle contains the JS entry,
processed WASM, generated JS modules and `version.json`. Inspect it with standard
ZIP tools, for example `unzip -l target/my_app.i2app`. The quick start includes
build commands for the Notes example.
Omit `-o` to create the bundle alongside the input with the same stem.
Use `wasm32-unknown-unknown` for the standard eframe launcher. The CLI checks
that the generated browser bindings expose `start()`.

For local development, pass the compiled `.wasm` directly to `i2app run`.
It uses `wasm-bindgen` on PATH and serves the generated bindings from memory.
A project with a WASM binary target can also use Virtual Desktop as its
[Cargo runner](docs/quick-start.md#用-cargo-run-启动).
On loopback, a single compiled Web app or a bundle without installation
metadata opens automatically. Pass several `.i2app` paths to open them from
their desktop or Dock shortcuts. Bundles without installation metadata
remain available for the server session.
Apps supplied to `run` can be uninstalled from the current desktop. The
bundled Notes, System Settings, Task Manager, App Manager and Files apps
are protected when loaded from the CLI's adjacent `apps/` directory.
Use `--wasm-bindgen /path/to/wasm-bindgen` to select a binary for serving WASM or packing.
Use `-m SOURCE:LOGICAL_PATH` (also `--mount`) with `run` to expose host files read-only.
Use `-c SOURCE:LOGICAL_PATH` (also `--copy`) with `pack` or `export-site` to copy
files into the output. Repeat the flag for each file or directory.
For `.i2app` input, command-line files take precedence over packaged files at matching paths.
Standard Web builds receive mounted resources as HTTP assets under `files/`.
Apps built with the Virtual Desktop standard library can also read them with
`std::fs`. Changes to a mount use an in-memory copy in the app. Unmounted files
under `/workspace` are shared within one local desktop page, and reload clears them.
With `i2app cargo-config`, the Virtual Desktop standard library runs ordinary
`std::thread` background tasks in Web Workers by default.
See [threaded Wasm builds](docs/quick-start.md#用-rust-线程执行后台任务) for browser requirements.
The CLI can also load the generated `.js` and adjacent `.wasm` of a compatible
Emscripten build. Virtual Desktop initializes a separate virtual working directory
before `start()`. Compatible Emscripten apps can run directly on the desktop or
be installed from an `.i2app` bundle. This path is experimental. The eframe 0.37 renderers used by
the examples require upstream changes for that build target.

Standalone previews open the app and its egui windows on one canvas.
The installable desktop manages shortcuts, the Dock, and independent apps.
Use `i2app export-site app.wasm -o target/desktop-site` to build
a standalone preview for a static host such as GitHub Pages. The exporter
includes `.nojekyll` and a scoped Service Worker that enables shared memory for
Wasm threads on hosts such as GitHub Pages. It also accepts a prebuilt `.i2app` bundle.
Pass `--no-service-worker` when the host or the site's existing Service Worker
already provides the isolation headers.
Add a preview title and release links with `--name`, `--download`, and `--link`.
`pack --site` and `export-site` also accept existing sites with an `index.html`.
See the [static site layout](docs/static-site.md) for the generated files and
browser startup sequence.

`desktop::request_capture(&ctx)`
returns a cancellable canvas readback with the displayed pixels and window
targets in paint order, including egui windows and deferred viewports.
The launcher attaches the desktop session before it creates the app.
On the installable desktop, window capture uses the window bounds. Composition
keeps popups and shadows visible without adding them as capture targets.
Capture includes the calling app's visible layers. Desktop capture permission
adds other apps and the displayed wallpaper. Grant it with `--screen-capture`
when packing an installable package or launching a development app.
Canvas readback requires no browser screen-sharing permissions.
Use egui's `show_viewport_deferred` for independent windows. Standard viewport
commands handle drag, resize and activation.

The WASM entry supplies the ordinary eframe App factory:

```rust,ignore
#[idea2crate_virtual_desktop::wasm_bindgen]
fn create_app() -> eframe::AppCreator<'static> {
    Box::new(|cc| Ok(Box::new(MyApp::new(cc))))
}
```

The attribute exports `start()` on WASM and keeps the same factory callable
by a native eframe host. Enable `launcher` for the eframe-based startup path.
Notes uses one binary target for both hosts. See [its entry point](../../examples/notes/src/main.rs)
for enabling the attribute and dependency only on WASM.
The launcher owns WebRunner, draws the main window, and forwards the App's
lifecycle hooks. Custom pages can set the window name with the standard
`application-name` meta tag. The fallback is the page title.
Use `pack --icon app.png` alongside the install metadata to set the app's icon
in the installer, on the desktop and in the Dock. Use a square PNG with
transparent padding, up to 512 KiB. A running app can update its own desktop and
Dock icon with the standard root `egui::ViewportCommand::Icon`.
`Icon(None)` or closing the app restores its package icon or the initial fallback.
The optional `cli` feature builds `i2app`, which serves the canvas
page, loading and error UI, and browser client.
The served `launch.mjs` exports `mount(start)`. Pass a callback that returns the
WebApp and forwards its input object to the generated `start` function.
The helper can call it again to restart the app. It releases the active
instance on stop or final page exit. A custom page can pass `{status: null}` to manage its own
loading UI. `launch_on`
accepts a custom canvas and WebOptions. See the [quick start](docs/quick-start.md)
for the dependency declarations, native-project adaptation and lifecycle handling.

## Attach to an existing web app

For an existing WebRunner, enable only `web` and attach the bridge directly:

Use the same egui **0.37** source/version as the application. In the existing web
creation callback, install an observer and retain its bridge alongside the app:

```rust,ignore
let session = idea2crate_virtual_desktop::BrowserSession::install(&cc.egui_ctx);
let bridge = idea2crate_virtual_desktop::web::AgentBridge::install(&cc.egui_ctx, &session)?;
// Retain `bridge` in the web entry/outer adapter for the lifetime of the page.
```

`install` is idempotent per Context. It enables accessibility, derives viewport
bounds/window hierarchy automatically and does not replace the app's UI or memory.
No `begin_frame`, window ID allocation or manual rectangle storage is required.
Use existing egui `labelled_by`/`accessible_name` for unnamed widgets; custom drawing
should expose a normal egui Response with widget information. Actions still go
through the application's real pointer/keyboard handling.

The bridge redirects browser copy/cut/paste to the instance's in-memory clipboard,
including ordinary `TextEdit` shortcuts and clipboard events. Applications can
use `Context::copy_image` and receive `Event::PasteImage` with shared immutable
pixels. Use `ViewportCommand::RequestPaste` for a menu or toolbar action.
Browser listeners are removed when the bridge drops.

For reset, the generated page disposes of the current WebApp and calls the same
AppCreator again. Each instance gets fresh egui and Virtual Desktop state, including its
in-memory clipboard. The surrounding desktop session stays
available. Use `?observe` to disable reset. A manually installed bridge supports
observations and clipboard isolation.

## Agent observations and actions

Retain one bridge per page. `window.idea2crateVirtualDesktop` is frozen and exposes `version`,
`snapshot()` and, when supported, `reset()`. There are no business-mutation or
synthetic click methods. `snapshot()` returns a fresh observation; `ready` means
egui has produced output, not that a compositor has acknowledged a visible frame.

Save `/client.mjs` from the running Virtual Desktop server beside your tests. Use that
same version's Playwright-compatible client with an already-open page:

```js
import {VirtualDesktopPage} from './client.mjs';
const app = new VirtualDesktopPage(page);
await app.ready();
await app.control('TextInput', 'Title', {window: 'Project brief'}).fill('New title');
await app.control('Button', 'Save', {window: 'Project brief'}).click();
const reviewed = await app.control('CheckBox', 'Reviewed', {window: 'Project brief'}).read();
console.assert(reviewed.checked === false);
await app.reset(); // Restart the app and wait for its first frame.
```

`ready()` finds the application inside the Virtual Desktop. Call it again after
reloading the page.
For custom hosts, pass `{frame}` to select the observation frame explicitly.
The client resolves each target from a fresh snapshot and sends real browser
input. Missing, ambiguous, disabled and outside-viewport controls have distinct
errors. Use window scope for ambiguous names, and reveal or scroll to offscreen
content using the app's UI.
The browser client releases its mouse button when a drag command fails.
Losing app focus cancels the in-progress gesture. `settle()` waits for two
animation frames using the browser test's default timeout.

Protocol v1 uses `[left, top, right, bottom]` rectangles in **egui points**.
For eframe web input, CSS coordinates are the canvas content origin plus the point
multiplied by `zoom_factor`; never multiply by device pixel ratio or infer scale
from the backing texture. The client assumes an untransformed, borderless canvas.
Window/widget IDs are opaque strings, not persistent selectors. Prefer role/name
and window scope. Roles are our own named protocol enum; unknown roles map to `Other`.
Controls include parent/window IDs, focused/disabled, checked/mixed, selected/expanded,
text/numeric values and numeric ranges when egui supplies them. TextRun glyph nodes
are omitted. Child relationships can include structural nodes without a control entry.

Additive fields are allowed; clients ignore unknown fields/roles. Breaking changes
require a protocol version change; Rust compatibility follows crate versions separately.
Observation structs are non-exhaustive and implementation state is private.

## Independent demo and acceptance

The source repository's [Notes example](../../examples/notes/) runs as an
ordinary eframe app in the desktop shell.

Repository CI compiles the bundled apps and the failing-constructor fixture to
WASM. The [development guide](../../docs/project.md#build-and-test-virtual-desktop)
describes the build and the separate `std::fs` test. In `tests/browser/`, run
`npm ci --ignore-scripts`, `npx playwright-core install chromium --only-shell`, then
`npm test`. The harness serves all WASM fixtures through the compiled CLI and
tests input, parallel contexts at DPR 1/2, startup failures, cleanup and JS module
imports. It starts the CLI with an empty PATH and no temporary directory.
`CHROMIUM_EXECUTABLE` optionally selects an existing headless Chromium binary.
A consuming application owns its business integration tests.

The host currently targets egui 0.37 and one canvas/bridge per page. Each agent uses
a fresh BrowserContext and page for parallel development checks.
Use a virtual machine or physical device on each
supported platform for final acceptance of native window management, permissions
and OS I/O. The consuming project configures its network fixtures.

## 中文

源码、独立 Demo 和浏览器回归由 Idea2Crate 仓库维护，通过固定提交的 Git 依赖接入，
暂未发布到 crates.io。浏览器上下文隔离浏览器状态，不代表构建命令、生成代码或
外部服务处于操作系统安全沙箱中。

面向应用交互 Demo 和 Agent 并行 UI 回归。CLI 接收 Cargo 产出的原始 `.wasm`，
自动生成浏览器绑定，也可以用 `pack` 生成便于分发的 `.i2app` 文件。
已有 Web 宿主也可只安装观察桥接。
业务界面继续使用标准 egui，不登记每个窗口，也不镜像业务状态。
观察负责控件名称、状态与窗口归属，测试环境负责内存剪贴板和可选重置。
虚拟桌面提供应用启动、移动、缩放和关闭。Agent 可在独立浏览器上下文中
并行进行快速模拟回归，最终仍需在相应平台的虚拟机或实体机上验收。
独立工作台的表单、文本、画布和多窗口都走正常 egui 输入。

MIT licensed. Original extraction copyright belongs to Snip2Pin contributors.
