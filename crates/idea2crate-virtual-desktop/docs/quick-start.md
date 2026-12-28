# Idea2Crate Virtual Desktop 快速入门

[打开在线桌面](https://idea2crate.github.io/Idea2Crate/examples/notes/) · [运行 CLI](#下载并验证-cli) · [指定启动应用](#指定启动应用) · [接入项目](#2-在自己的项目接入) · [发布静态站点](#导出到-github-pages)

项目用 Cargo 编译出原始 `.wasm`，然后交给 `i2app pack`。
`pack` 调用 PATH 上匹配版本的官方 `wasm-bindgen`，生成绑定并打包为一个 `.i2app` 文件。
启动本地 Web 服务只需要 CLI 和这一个文件。

当前 SDK 源码要求 Rust 1.101.0 或更新版本，配合 egui/eframe 0.38.1。使用随包的 Wasm 标准库编译时，还需按[兼容性表](https://idea2crate.github.io/Idea2Crate/#rust)选择精确的 Rust 版本。运行已打包的应用无需安装 Rust。
标准启动器使用 eframe 的默认 `WebOptions`。保留 eframe 默认特性的应用在支持 WebGPU 的浏览器中使用 WGPU。
网页应用沿用 egui 的默认字体。缺失字形由浏览器用系统字体绘制，虚拟桌面的应用 Worker 也使用相同的回退方式。
项目负责让共享 UI 可编译到 WASM，并适配截图、文件系统、全局快捷键等原生能力。

## 下载并验证 CLI

从 [GitHub Releases](https://github.com/Idea2Crate/Idea2Crate/releases) 下载适合本机的归档和同名 `.sha256` 文件。使用现有项目时，选择与启动器和宏一致的版本。把 `ARCHIVE` 换成完整文件名，校验失败时停止。

```sh
shasum -a 256 -c ARCHIVE.sha256
tar -xzf ARCHIVE
cd virtual-desktop
./bin/i2app --version
./bin/i2app run --open notes -p 0 --no-system-clipboard
```

打开终端打印的网址。在记事本保存 `trip.txt`，再从文件管理器双击它。按 Ctrl+C 停止服务。
下文的 `i2app` 指解压目录里的 `bin/i2app`，请保留旁边的 `apps/` 和配套的 `share/`。

macOS 的 `bin/i2app` 使用固定自签名证书，未经 Apple 公证。按包内 `SECURITY.md` 或[同版本安全报告](https://github.com/Idea2Crate/Idea2Crate/tree/main/docs/releases)核对身份。签名校验失败时停止运行，重新核对来源。

## 安装应用到虚拟桌面

`run` 在一个端口提供桌面和所有应用。通过 HTTPS 或回环地址打开桌面后，把可信的
`.i2app` 拖进去，或从 Desktop 菜单选择文件，查看版本、兼容性和权限后确认安装。
安装包留在浏览器里。手动安装的应用、主题和壁纸只用于当前桌面页面。
用浏览器的刷新命令或新开页面时，桌面重新读取启动清单并下载本页所需的应用资源。
同一页内重新打开应用时，浏览器可以复用 JS 和 WASM 缓存。
同时测试多份构建可用 `-p 0` 分配空闲端口。
新桌面默认使用潮汐壁纸。可在 System Settings 的 Appearance 中切换主题、壁纸预设或选择自己的图片。

下面的完整桌面示例用 [Virtual Desktop 标准库](#用标准库读写挂载文件) 构建，
使记事本和文件管理器能读写挂载文件。

```sh
cargo build --release --locked -p idea2crate-virtual-desktop --features cli --bin i2app
cli=target/release/i2app
cargo build --release --locked --target wasm32-unknown-unknown \
  --config "$("$cli" cargo-config)" \
  -p virtual-desktop-notes -p virtual-desktop-system-settings -p virtual-desktop-tools
wasm=target/wasm32-unknown-unknown/release
"$cli" pack "$wasm/virtual-desktop-notes.wasm" --app-id org.idea2crate.notes \
  --name Notes --app-version 0.1.0 --icon examples/notes/icon.png \
  -c examples/notes/example.txt:example.txt -o target/release/apps/notes.i2app
"$cli" pack "$wasm/virtual_desktop_system_settings.wasm" --app-id org.idea2crate.settings \
  --name "System Settings" --app-version 0.1.0 --desktop-settings \
  --icon apps/system-settings/icon.png -o target/release/apps/system-settings.i2app
"$cli" pack "$wasm/task-manager.wasm" --app-id org.idea2crate.task-manager \
  --name "Task Manager" --app-version 0.1.0 --desktop-settings \
  --icon apps/desktop-tools/task-manager.png -o target/release/apps/task-manager.i2app
"$cli" pack "$wasm/app-manager.wasm" --app-id org.idea2crate.app-manager \
  --name "App Manager" --app-version 0.1.0 --desktop-settings \
  --icon apps/desktop-tools/app-manager.png -o target/release/apps/app-manager.i2app
"$cli" pack "$wasm/files.wasm" --app-id org.idea2crate.files \
  --name Files --app-version 0.1.0 --desktop-settings --icon apps/desktop-tools/files.png \
  -c examples/notes/example.txt:example.txt -o target/release/apps/files.i2app
"$cli" run
```

宿主每次打开桌面时都会加载可执行文件旁 `apps/` 下的应用包。
以上命令从仓库根目录运行，预装包输出到 `target/release/apps/`。
只有随宿主加载的记事本、系统设置、任务管理器、应用管理器和文件管理器是受保护的内置应用。
[系统设置](../../../apps/system-settings/)可以更换壁纸和查看宿主版本。
[桌面工具](../../../apps/desktop-tools/)包括任务管理器、应用管理器和文件管理器，
各自打包安装。任务管理器可切换或结束应用。应用管理器可安装、替换和卸载普通应用，
也包括由 `run` 指定的应用。卸载只作用于当前桌面，刷新后从本次启动配置重新加载。

记事本通过[统一的文件选择接口](../../idea2crate-file-dialog/) 打开和另存为。
虚拟桌面显示系统文件选择窗口，原生应用调用对应操作系统的对话框，独立导出的 Web 页面使用共用的 egui 对话框。
应用用 `FileDialog::new` 发起选择，在每次绘制时通过 `show` 接收路径、取消或错误。选择完成后，应用使用 `std::fs` 读写文件。
本地多应用桌面里的应用在同一页面共享 `/workspace` 下新建的文件。
包内资源和命令行挂载保留各自的路径，同名的顶层挂载在当前应用内优先。
例如在记事本中把文本另存到工作区，再从文件管理器双击该文件即可继续编辑。
已有打开的文档会获得焦点，其他文档可以留在各自的窗口中。
宿主转交工作区路径，记事本用标准 Rust 文件接口读取。各应用仍可单独读取自己的包内资源。
共享文件只保存在当前桌面页面内存，关闭单个应用后仍可从同一桌面打开。
刷新、关闭页面或另开标签页时，从空的共享层开始。
单应用静态导出可使用该应用的内存文件系统。
共享文件 I/O 使用普通的 Rust 工作线程。浏览器界面线程访问共享路径时返回 `WouldBlock`。
同一桌面页内重复打开应用会复用文件清单和图标。刷新页面会重新读取清单及实时挂载的文件大小。
桌面图标、Dock、窗口菜单和时钟由宿主管理。普通应用沿用 `AppCreator`。
安装预览、桌面和 Dock 共用通过 `pack --icon icon.png` 指定的包图标，文件上限为 512 KiB。
建议使用带透明留白的正方形 PNG。更新已有应用的默认图标时，保持应用 ID 并重新打包，在桌面确认替换。
运行中的应用可向根 viewport 发送标准 `egui::ViewportCommand::Icon(Some(icon))` 更新自己的桌面和 Dock 图标。
发送 `Icon(None)` 或关闭应用后，会恢复包图标；包未指定图标时显示应用首字母。
应用首次请求截取整个虚拟桌面时，系统会要求授权。可在「系统设置 → 安全」里按应用修改权限。

可安装的包需要应用 ID、名称、应用版本和宿主接口要求。宿主兼容同主版本
且不高于当前版本的接口要求。桌面的所有应用由同一个只读 HTTP 服务提供资源。
`export-site` 可以把同一桌面或单个应用发布为静态站点。
端口用 `-p` 或 `--port` 指定。安装桌面默认使用 8080，直接启动开发应用时默认选可用端口。

### 指定启动应用

从 alpha.5 起，`run` 和 `export-site` 使用相同的启动规则。

```sh
i2app run a.i2app b.i2app --no-open c.i2app --no-open d.i2app
i2app run --open notes --open files
i2app export-site --open notes --no-system-clipboard -o site
i2app export-site a.i2app --no-open b.i2app -o demo
```

- 每个普通位置参数都启动一个应用，第一个在最前面。第一条命令打开 A 和 B，C 和 D 只加入桌面。需要恢复旧版的多包空桌面时，在**每个包**前加 `--no-open`。
- `--open` 只启动随 CLI 提供的内置应用，可重复。可用短名 `notes`、`files`、`settings`、`app-manager`、`task-manager`，也可写完整 ID，如 `org.idea2crate.notes`。内置包缺失或已被显式指定的包替换时，命令会报错。
- 同一应用 ID 不能同时指定为普通位置参数和 `--no-open`，即使两个包的路径或版本不同。
- 不指定应用时只显示桌面。浏览器里临时安装的包仍需手动打开。单个包要导出到完整桌面并自动启动，可用 `export-site --desktop a.i2app -o site`。

### 内置应用快捷键

先激活目标窗口。在 macOS 上用 ⌘ 代替 Ctrl。浏览器或系统保留某些快捷键时，用窗口内的按钮执行相同操作。

| 应用 | 操作 |
| --- | --- |
| 记事本 | Ctrl+N 新建窗口，Ctrl+O 打开，Ctrl+S 保存，Ctrl+Shift+S 另存为。Ctrl+F 查找，Ctrl+G 和 Ctrl+Shift+G 前后跳转，Esc 关闭查找栏 |
| 文件、应用和任务管理器 | Ctrl+F 搜索，Esc 清空搜索，↑ 和 ↓ 选择，Enter 打开或切换。退出输入框后用 Delete 请求删除、卸载或结束任务，仍需确认 |
| 文件管理器 | Alt+↑ 或 Ctrl+↑ 返回上一级，Ctrl+Shift+N 新建文件夹，F5 刷新 |
| 应用管理器 | Ctrl+O 选择安装包 |
| 系统设置 | Ctrl+1、Ctrl+2、Ctrl+3 分别打开外观、安全和关于 |

## 1. 运行完整示例

在 Idea2Crate 仓库根目录执行。首次构建时，准备上文的 Virtual Desktop 标准库和匹配的 `wasm-bindgen`。

```sh
cargo install --locked --bin wasm-bindgen wasm-bindgen-cli --version '=0.2.131'
cargo build --release --locked -p idea2crate-virtual-desktop --features cli --bin i2app
cargo build --release --locked -p virtual-desktop-notes --target wasm32-unknown-unknown \
  --config "$(./target/release/i2app cargo-config)"
./target/release/i2app pack target/wasm32-unknown-unknown/release/virtual-desktop-notes.wasm \
  --app-id org.idea2crate.notes --name Notes --app-version 0.1.0 \
  --icon examples/notes/icon.png -c examples/notes/example.txt:example.txt \
  -o target/web/notes.i2app
./target/release/i2app run target/web/notes.i2app
```

第一次构建需要工具链声明的 `wasm32-unknown-unknown` target。启动时会打印监听信息，
例如 `Serving HTTP on 127.0.0.1 port 8080 (http://127.0.0.1:8080/) ...`。
打开命令打印的网址，记事本会随桌面启动。用 `run -p 0` 可选用空闲端口，
以便同时启动多个进程。也可以让多个 BrowserContext 共用一个服务，资源响应可并行处理，
每个页面仍有独立的 App 和内存剪贴板。

默认监听本机回环地址 `127.0.0.1`。Ctrl+C 结束服务。
从旧版迁移时，将启动命令改为 `run APP.i2app`，将打包输出改为
`pack INPUT -o OUTPUT.i2app`。已有的 `.egsx` 包可以直接把后缀改成 `.i2app`，沿用原有 ZIP 内容和包版本。

直接用 `run` 启动单个原始 WASM 时会自动打开应用主窗口。
主窗口和应用创建的其他窗口共享画布。应用可在创建时通过 egui 的
`style.spacing.default_area_size` 指定主窗口的初始内容区大小，单位为逻辑点。
宿主另计标题栏和边框。可用空间不足时窗口会缩小，应用应允许内容滚动或重新排布。
拖动标题栏移动窗口，拖动边缘或端角缩放。多应用桌面的图标和顶部 Dock 由宿主管理。
Virtual Desktop 将标准 `show_viewport_deferred` 的子窗口显示在同一桌面上。
回调保留自己的 `ViewportId` 和窗口内坐标。应用仍通过标准 `close_requested()`
处理关闭按钮。
`with_decorations(false)` 可创建没有标题栏的窗口，Virtual Desktop 在内容区外绘制细边框。
应用里的拖动、缩放和激活控件可发送标准 `ViewportCommand::StartDrag`、`BeginResize` 和 `Focus`。
`show_viewport_immediate` 使用 egui 的嵌入窗口。依赖系统窗口命令的行为仍需要在原生平台验收。
应用可以通过 `ctx.os()` 和 `ctx.format_shortcut()` 显示浏览器所在系统的快捷键。
按键位置固定的快捷键可从 `egui::Event::Key` 读取 `physical_key.unwrap_or(key)`，避免 Shift 改变字符后匹配失败。
原生系统菜单、菜单栏状态项或托盘图标如果需要下游宿主为 Virtual Desktop 单独适配或注册，
该能力就不纳入 Virtual Desktop 支持范围，仍在对应原生平台验证。
文本提示直接关联控件，如 `desktop::tooltip(&button, "在新窗口中新建笔记")`。
子窗口里的提示由宿主在桌面上用 egui 绘制，可以超出子窗口边界。
根窗口和原生构建使用 egui 的窗口内提示。参见 [记事本工具栏](../../../examples/notes/src/app.rs)。
已有的 `X11WindowType::Tooltip` 延迟视口仍可用。独立浮层需要指定位置和尺寸，
设置 `with_active(false)` 和 `with_mouse_passthrough(true)`，让鼠标继续操作下方窗口。

用 `Context::request_screenshot()` 截取当前 egui 视口。跨应用截图需要单独评估。
确实需要壁纸、其他应用和窗口边界时，用 `desktop::request_capture(ctx)` 发起请求，
每帧调用请求的 `poll(ctx)` 直到返回结果。
虚拟桌面分别限制授权等待时间和取帧时间。独立运行时，接口回退到当前画布，取帧超时为 5 秒。
应用用传给 `App::ui` 的 `Ui` 布局主窗口内容。需要桌面坐标时，可读取
`Context::viewport_rect()`。独立网页用标准 `application-name` 元信息提供窗口名称。
可安装应用使用包内的名称和图标。

记事本的 `src/main.rs` 用同一个 `create_app()` 生成两个入口，原生调用 `eframe::run_native`，
WASM 由属性宏导出 `start()`。界面代码放在 `src/app.rs`。在仓库根目录运行
`cargo run --release --locked -p virtual-desktop-notes` 可打开原生窗口。
见 [记事本完整示例](../../../examples/notes/)。

## 2. 在自己的项目接入

使用发行包时，把启动器锁定到下载的 CLI 版本。下面的例子对应已发布的 alpha.5，沿用它的 egui/eframe 0.37。使用其他版本时从对应标签打开本指南。

```toml
[lib]
crate-type = ["cdylib"]

[dependencies]
idea2crate-virtual-desktop = { version = "=1.0.0-alpha.5", git = "https://github.com/Idea2Crate/Idea2Crate", tag = "v1.0.0-alpha.5", features = ["launcher"] }
eframe = { version = "0.37", default-features = false, features = ["glow", "default_fonts"] }
```

使用当前源码时，从同一提交构建 CLI、标准库和应用。将上面 SDK 的 `version` 和 `tag` 替换为 `rev = "<完整提交 SHA>"`，把应用的 `eframe` 和直接使用的 `egui`、`egui-winit` 一起升到 `0.38.1`。用 `cargo tree --target wasm32-unknown-unknown -i egui` 确认应用和 SDK 共用同一份 egui。

`cdylib` 产出交给 `pack` 的原始 `.wasm`。同一个库还要供其他 Rust 目标链接时，再加上 `rlib`。

在共用代码中提供 App 构造函数：

```rust,ignore
#[idea2crate_virtual_desktop::wasm_bindgen]
fn create_app() -> eframe::AppCreator<'static> {
    Box::new(|cc| Ok(Box::new(MyApp::new(cc))))
}
```

属性宏接收无参数、同步的工厂函数，每个 WASM 模块声明一次。
`i2app run` 在每个应用自己的 Web Worker 中调用宏生成的入口，并把桌面上的
`<canvas>` 交给它绘制。浏览器需支持 OffscreenCanvas 和 Worker 中的 WebGL 2。
用旧版宏构建的应用需要重新编译，已有 `.i2app` 包需要重新打包。
独立导出的网页通过宏生成的 `start()` 使用 eframe 的网页启动器。
应用使用自定义渲染时，虚拟桌面 Worker 当前只提供创建阶段的 Glow 上下文，
每帧的 `eframe::Frame` 使用 eframe 的空构造。
原生入口可把同一个 `create_app()` 交给 `eframe::run_native`，应用初始化共用同一条路径。
沿用项目原生入口的 eframe 特性，例如 Linux 上使用的 `x11` 或 `wayland`。
平台专属依赖和实现由宿主入口或适配层管理。

安装与依赖使用同一提交的 Virtual Desktop CLI：

```sh
cargo install --locked --git https://github.com/Idea2Crate/Idea2Crate --rev REVIEWED_COMMIT_SHA --features cli --bin i2app idea2crate-virtual-desktop
```

在应用目录编译 WASM，并查看应用锁定的 `wasm-bindgen` 版本。使用 `std::fs`
读取挂载资源或使用 `std::thread` 时，先[准备配套标准库](#用标准库读写挂载文件)，
再给以下 `cargo build` 加上 `--config "$(i2app cargo-config)"`。

```sh
rustup target add wasm32-unknown-unknown
cargo build --release --lib --target wasm32-unknown-unknown
cargo tree --locked --target wasm32-unknown-unknown -i wasm-bindgen --depth 0
```

标准 eframe 接入使用 `wasm32-unknown-unknown`。打包时 CLI 检查 WASM 格式和
生成的浏览器绑定是否导出 `start()`。

用上一步查到的版本核对 `wasm-bindgen --version`，需要安装时将下面的
`0.2.131` 换成应用解析到的版本。

```sh
cargo install --locked --bin wasm-bindgen wasm-bindgen-cli --version '=0.2.131'
```

打包并启动服务：

```sh
i2app pack target/wasm32-unknown-unknown/release/my_app.wasm -o target/my_app.i2app
i2app run target/my_app.i2app
```

将 `my_app` 换成项目库的实际文件名。项目自行选择 Cargo features、profile 和输出目录。
省略 `-o` 时，`pack` 在输入文件旁生成同名 `.i2app`。用 `-o` 或 `--output` 可指定路径。
默认从 PATH 查找命令。`run` 和 `pack` 都可以用
`--wasm-bindgen /path/to/wasm-bindgen` 指定可执行文件。
`pack` 在临时目录生成绑定，保留额外 JS 模块的相对路径，完成后清理临时文件。
已有生成好的网页绑定时，也可直接把 JS 入口传给 `pack`。
入口旁应有同名的 `*_bg.wasm`。配套 WASM 的文件头校验失败时，CLI 会报告文件名并保留已有的输出包。

本地开发时也可以直接启动编译后的 WASM：

```sh
i2app run target/wasm32-unknown-unknown/release/my_app.wasm
```

CLI 调用选定的 `wasm-bindgen`，把生成的资源读入内存后清理临时文件。
通过回环地址单独运行普通 `.wasm`、wasm-bindgen 的 `.js` 或未声明安装信息的 Web `.i2app` 时，
应用会在虚拟桌面自动打开，并在桌面和 Dock 中显示。每个桌面页面根据当前 CLI 的启动清单载入应用。
应用可以直接读取自己的渲染结果。使用桌面截图接口截取其他应用和壁纸时，由虚拟桌面询问权限。
允许或拒绝只对当前桌面页面生效。
分发时可以只交付 `.i2app`，用 Virtual Desktop CLI 打开。

包体使用标准 ZIP，条目以未压缩方式存储。运行 `unzip target/my_app.i2app -d target/inspect` 即可解包。
根目录的 `version.json` 记录 `format_version`、`entry` 和
`packer_version`。用原始 WASM 打包时，自动记录运行的 `wasm-bindgen` 版本。
`--app-version` 可记录应用版本，`--wasm-bindgen-version` 可指定预期工具版本。
服务用 `format_version` 判断兼容性。应用通过自身地址的 `/version.json` 提供当前包的版本。

需要固定端口或指定监听地址时，可以加上 `-p PORT` 或 `--port PORT`，
以及 `-b ADDRESS` 或 `--bind ADDRESS`。

```sh
i2app run target/my_app.i2app -p 8000 --bind ::1
```

这个命令打印 `Serving HTTP on ::1 port 8000 (http://[::1]:8000/) ...`。
端口 `0` 让系统分配空闲端口。默认监听 `127.0.0.1`，也可用 `localhost`、`::1` 或 `[::1]`。
启动地址写到标准输出。请求日志写到标准错误，记录客户端 IP、服务端口、方法、路径和状态码。
查询参数不进入日志。打开和关闭已安装应用的窗口由浏览器处理。

### 从其他设备打开完整桌面

普通 HTTP 可以打开桌面。用运行服务器的本机浏览器打开命令打印的回环地址，
或者在另一台设备上使用服务器的网卡 IP。通过域名访问时，用 `--host` 指定该域名。

```sh
i2app run my_app.i2app --bind :: --port 8080
```

Snip2Pin 等使用 WASM 线程的应用需要安全上下文。跨设备运行它们时，用浏览器信任的
HTTPS 证书启动桌面。`--host` 填证书对应的域名或 IP。

```sh
i2app run my_app.i2app --bind :: --host desktop.example.net \
  --tls-cert fullchain.pem --tls-key privkey.pem
```

用其他设备打开 CLI 打印的 HTTPS 地址。桌面和各应用共用一个 TCP 端口。
访问者能读取启动命令显式提供的包和挂载资源。应用与桌面同源，只运行可信的应用包，
并将 TLS 私钥放在所有挂载目录之外。

`run` 使用包索引按需读取 ZIP 条目，通过 HTTP 分段发送文件。它直接从源路径
读取挂载文件。两者都支持 Range 请求。应用对挂载文件的更改留在当前桌面页面的写时
复制层，刷新页面会丢弃。启动时读取应用包索引，更换包或挂载路径后需要重启 `run`。
发布静态站点时，使用 [`i2app export-site`](#导出到-github-pages)。
请求只能读取启动时已登记的资源。实时挂载中的符号链接、硬链接和特殊文件会被拒绝。
用 `i2app run --help` 或 `i2app pack --help` 查看各自的参数。

### 用 Cargo run 启动

已有 WASM 二进制目标的项目可以在自己的 `.cargo/config.toml` 中选择启动器：

```toml
[target.wasm32-unknown-unknown]
runner = ["i2app", "run"]
```

```sh
cargo run --release --target wasm32-unknown-unknown -- -p 8080
```

Cargo 继续编译 WASM，完成后将产物路径及 `--` 后的参数传给启动器。仅构建
`cdylib` 的项目继续用 `i2app run` 指定生成的文件。

### 挂载和复制应用文件

每个参数指定一个文件或目录。用最后一个冒号分隔磁盘源路径和应用看到的相对路径，
支持 Windows 盘符。逻辑路径用 `/` 分隔。
路径含有空格时，给整个参数加引号。

```sh
i2app run app.wasm -m ./local-draft.txt:notes/draft.txt -m "./sample assets:assets"
i2app pack app.wasm -c ./local-draft.txt:notes/draft.txt -c "./sample assets:assets" -o app.i2app
i2app run app.i2app -m ./revised-draft.txt:notes/draft.txt
i2app export-site app.i2app -c ./revised-draft.txt:notes/draft.txt -o target/desktop-site
```

`run -m`（`--mount`）记录宿主路径，收到请求时以只读方式打开原位置的文件。
在浏览器外修改已有文件后，下次从服务器挂载时会读取新内容。
新增目录项后重新启动服务以更新路径索引。`pack -c`（`--copy`）把文件内容复制进 `.i2app`，
`export-site -c`（`--copy`）复制到站点。

运行本地 `.i2app` 时，服务端启动时索引 ZIP 条目并检查必要的元数据，收到请求后才从磁盘读取条目内容。
升级包后重启服务，以便重新建立索引。

使用 `.i2app` 时先应用包内文件，再应用命令行文件。遇到路径冲突时，命令行文件优先。
桌面中临时挂载只对命令行明确指定的应用包生效。
源目录递归收录可见普通文件，跳过隐藏文件和符号链接。同一层中重复或冲突的逻辑路径会报错。

挂载文件也由宿主通过 `files/` 提供。需要应用直接通过 `std::fs` 使用这些文件时，
用下节的 Wasm 标准库构建。
`i2app run` 可通过 HTTP `Range: bytes=…` 读取挂载文件的单个字节区间。

### 用标准库读写挂载文件

Virtual Desktop 支持使用配套标准库构建的 `wasm32-unknown-unknown` 应用。保留原来的
eframe 入口和应用代码，构建时让 Cargo 加载 `i2app cargo-config` 输出的配置路径。

```sh
cargo build --release --target wasm32-unknown-unknown --config "$(i2app cargo-config)"
i2app run app.wasm -m ./draft.txt:notes/draft.txt
```

#### 核对编译器和标准库

从当前源码构建的 CLI 支持离线查询。早期发行版没有这条命令，请在[兼容性表](https://idea2crate.github.io/Idea2Crate/#rust)里查下载包的版本。即使 CLI 版本号相同，源码构建也可能已切换工具链。

```sh
i2app sysroot list
i2app sysroot list --json
```

查询列出当前 `rustc` 和安装目录内可用的线程版、单线程版。没有编译器时仍可查询，JSON 中的 `rustc` 为 `null`。只有完整提交号相同的条目才标为匹配。命令不会下载标准库或切换工具链。

遇到不匹配时，在同一终端将 `RUSTUP_TOOLCHAIN` 设为表中对应的已安装版本，再运行上面的构建命令。只给 `cargo` 加 `+版本` 会漏掉先执行的 `i2app cargo-config`。自带编译器的项目应为两条命令设置同一个 `RUSTC`。全局 `RUSTFLAGS` 或 `CARGO_ENCODED_RUSTFLAGS` 会覆盖目标配置，请改用 Cargo 的目标 `rustflags`。

默认使用带 Web Worker 线程支持的版本，位于安装前缀下的 `share/i2app/sysroots/<commit-hash>-threads/`。给 `cargo-config` 加 `--single-threaded` 可选择单线程版。单独解压的标准库用 `--sysroot DIRECTORY` 指向包含 `i2app-sysroot.json` 的目录。两种模式都校验编译器和接口版本。

#### 从源码构建线程版

本地编译的 `target/release/i2app` 在 `target/` 下查找配套资源。准备好[仓库工具链](../../../rust-toolchain.toml)和 Python 3.11 以上版本后，可在仓库根目录运行以下命令。输出目录应为空。脚本下载并校验官方 `rust-src` 归档，使用临时目录编译。

```sh
bash scripts/build-virtual-desktop.sh sysroot target/share/i2app/sysroots
target/release/i2app sysroot list
```

新版线程标准库在启动应用前仅加载文件路径和大小。应用可用
`notes/draft.txt` 或 `/workspace/notes/draft.txt` 访问同一文件。
用 `std::fs` 首次读取时才下载内容。在虚拟桌面里，应用的界面线程和 Rust 工作线程都可读。
例如，`File::seek` 后读取一段数据时，浏览器只请求该范围。目录、存在性和大小查询
使用挂载清单。独立网页的浏览器主线程上的阻塞读取会返回 `WouldBlock`。
虚拟桌面中，应用超过 1 秒未响应时，鼠标悬停在该应用的窗口上会显示等待光标，恢复响应后还原。
静态托管忽略 Range 时，浏览器会接收完整响应并取出所需范围。

首次修改挂载文件时，需要保留的字节复制到当前应用的内存副本。清空文件后覆盖写入时直接
使用空副本。同一桌面中的应用共享其工作区，刷新页面会丢弃副本。服务器端的文件始终只读。
使用旧标准库或 `--single-threaded` 构建的应用继续在启动时加载文件内容。
启用按需读取需用新版线程标准库重新构建，应用代码沿用已有的 Rust 工作线程和文件接口。
文件使用 UTF-8 路径，支持常规文件和目录操作，链接、文件锁和时间戳不受支持。

### 用 Rust 线程执行后台任务

配套标准库默认支持 `std::thread::spawn` 和 `std::thread::Builder::spawn`，调用时会启动 Web Worker。
线程共享同一应用的 Wasm 内存和挂载文件系统。应用入口及业务代码沿用普通 Rust 写法。

- 在虚拟桌面里，应用的界面也由 Worker 执行。耗时操作仍宜交给 Rust 工作线程，以保持该应用窗口响应。
  独立网页的浏览器主线程上，用通道的 `try_recv` 接收结果，或者在
  `JoinHandle::is_finished` 返回 true 后调用 `join`。
- 线程构建使用共享内存和 `panic=abort`。Worker 启动失败或崩溃时，浏览器丢弃该应用实例，
  刷新页面可重新打开应用。
- `i2app run` 自带浏览器隔离所需的 HTTP 响应头。`i2app export-site` 默认附带
  Service Worker，为 GitHub Pages 等静态托管补充这两个响应头。站点需使用 HTTPS
  或回环地址。首次访问时浏览器注册 Worker，自动重载一次，再启动应用。
- 已由服务器或站点自己的 Service Worker 提供隔离时，可以用 `export-site --no-service-worker`。
  这也会停用桌面从浏览器本地安装应用包的功能，随站点发布的应用仍可使用。
  隔离使用 `Cross-Origin-Opener-Policy: same-origin` 和
  `Cross-Origin-Embedder-Policy: require-corp`。站点已有 PWA Worker 时，可由已有 Worker
  提供响应头，浏览器每个作用域只保留一份注册。
- 需要构建单线程应用时，使用 `i2app cargo-config --single-threaded`。
  对应标准库位于 `share/i2app/sysroots/<commit-hash>/`，
  可用上节的标准库构建命令加 `--single-threaded` 生成。

### 导出到 GitHub Pages

#### 完整桌面

保留 CLI 旁的 `apps/` 目录。下面三条命令分别导出内置桌面、
加装一个应用的桌面和加装多个应用的桌面。每个输出目录都可以独立部署。

```sh
i2app export-site -o target/desktop
i2app export-site --desktop target/my_app.i2app --no-system-clipboard -o target/demo
i2app export-site target/my_app.i2app target/other.i2app -o target/suite
```

桌面与 `i2app run` 使用相同的 Dock、窗口管理、应用清单和共享文件系统。
同 ID 的显式包会替换内置包。单个 WASM 或 JS 入口加上 `--desktop` 后也会在桌面窗口里启动。
公开演示可用 `--no-system-clipboard` 让剪贴板初始只在当前页共享。
点击桌面版本号可访问 `--link` 添加的资料。

静态站点无法实时挂载开发机文件。用 `--copy` 把所需资源复制给显式指定的应用。
站点中的所有文件都可被访问者下载，只加入可公开的内容。用户在桌面内保存的文件和
临时安装的应用仅在当前标签页的这次会话有效，刷新后恢复为导出时的状态。

#### 独立应用

只传一个输入且省略 `--desktop`、`--open` 和 `--no-open` 时，站点直接打开这个应用。

```sh
i2app export-site target/wasm32-unknown-unknown/release/my_app.wasm -o target/desktop-site
```

这个路径调用匹配版本的 `wasm-bindgen`，也可用 `--wasm-bindgen PATH` 指定它。已有 `.i2app` 时，直接用包内的绑定：

```sh
i2app export-site target/my_app.i2app -o target/desktop-site
```

从 WASM 或已有的 wasm-bindgen JS 导出时，可用 `--name` 生成带标题的公开演示页，
并用 `--download` 提供 HTTPS 下载链接。`--link` 可重复，每次接受一个标签和一个 HTTPS URL 或本地公开文件。
本地文件按文件名复制到 `links/`。可用 `英文|中文` 提供双语标签。

```sh
i2app export-site target/wasm32-unknown-unknown/release/my_app.wasm \
  --name 'My App' --download 'https://example.org/my-app/releases' \
  --link 'Third-party notices|第三方许可' THIRD_PARTY_NOTICES.txt \
  -o target/public-demo
```

`--wasm-bindgen-version VERSION` 可以校验原始 WASM 导出使用的绑定生成器版本。

#### 发布站点

输出目录须为新目录或空目录。生成目录包含根 `index.html` 和 `.nojekyll`，资源路径适用于站点根目录和仓库子路径。
用 GitHub Actions 部署时，将整个 `target/desktop-site/` 传给 `actions/upload-pages-artifact`，随后由部署任务调用 `actions/deploy-pages`。仓库管理 Pages 发布来源及部署权限。 [GitHub Pages 工作流](https://docs.github.com/en/pages/getting-started-with-github-pages/using-custom-workflows-with-github-pages)
浏览器从根 `index.html` 打开桌面或独立应用。GitHub Pages 上首次打开桌面或使用 Rust 线程的独立应用时，
Service Worker 会补充隔离响应头并自动重载一次。
各文件的用途和浏览器加载顺序见[静态站点产物](static-site.md)。

## 3. 接入现有项目时的配置

- 普通 App 和业务逻辑放在可共享的模块或 library，入口只替换构造函数。
- egui/eframe 必须保持兼容版本和来源。项目使用 Git 补丁时，在自己的 workspace 中统一 `[patch.crates-io]`。
- 原生专属依赖按 target 限制，Web 入口提供浏览器实现或生成的测试数据。

已有 `src/main.rs` 的项目可以沿用二进制目标，见 [记事本的入口](../../../examples/notes/src/main.rs)。
把原来传给 `eframe::run_native` 的闭包提取为 `create_app()`，继续使用原生窗口选项。
在文件开头加 `#![cfg_attr(target_arch = "wasm32", no_main)]`，把原生 `main()` 限定为非 WASM 目标，
给工厂加 `#[cfg_attr(target_arch = "wasm32", idea2crate_virtual_desktop::wasm_bindgen)]`。
将 Virtual Desktop 依赖放在 `[target.'cfg(target_arch = "wasm32")'.dependencies]`。
原生用 `cargo check --bin my-app` 检查，网页用
`cargo build --release --bin my-app --target wasm32-unknown-unknown` 生成 `my-app.wasm`，再交给 `pack` 或 `run`。
已有库入口的项目可沿用第 2 节的 `cdylib` 方式。

可以用 [egui 0.38.1 的 Hello World](https://github.com/emilk/egui/blob/0.38.1/examples/hello_world/src/main.rs)
验证这条路线。保留它的字段、控件和图片加载代码，按上述步骤接入后，在两个独立
BrowserContext 中分别修改姓名并点击不同次数的 **Increment**。分别核对各页面显示的
姓名和年龄，就能同时检查浏览器输入、应用状态更新和会话隔离。

| 应用内容 | 项目负责 |
| --- | --- |
| 标准表单、窗口、文本编辑、自绘画布 | 复用 Rust UI，自绘控件补充可访问名称 |
| 文件系统、截图、系统剪贴板、全局快捷键 | 浏览器能力或内存测试替身 |
| 本地存储、网络请求、异步任务 | 数据隔离、任务取消和可选重置 |

普通 `egui::Window` 可直接在网页里拖动和缩放。依赖原生窗口管理器的行为应在对应平台验收。

## 4. Agent 用正常浏览器输入操作

从正在运行的服务获取同一版本的 `client.mjs`，放在测试脚本旁边。用终端打印的地址替换下面的示例地址。

```sh
curl -fS http://127.0.0.1:49152/client.mjs -o client.mjs
```

下面的脚本从 Dock 打开记事本，输入文字，再确认「新建」会打开另一个空白文档。
`browser` 是已启动的 Playwright 浏览器，`demoUrl` 是[在线桌面](https://idea2crate.github.io/Idea2Crate/examples/notes/)或已安装记事本的本地桌面网址。

```js
import {VirtualDesktopPage} from './client.mjs';

const context = await browser.newContext();
try {
  const page = await context.newPage();
  await page.goto(demoUrl);
  await page.locator('#dock button[data-app-id="org.idea2crate.notes"]').click();
  const app = new VirtualDesktopPage(page, {canvas: 'canvas[data-app-id="org.idea2crate.notes"]'});
  await app.ready();
  await app.waitForSnapshot(({controls}) => controls.some(c => c.key === 'NoteText'));
  const editor = app.byKey('NoteText');
  await editor.fill('Next idea');
  const {window: first, value} = await editor.read();
  if (value !== 'Next idea') throw new Error('正文没有更新');
  await app.byKey('New', {windowId: first}).click();
  await app.waitForSnapshot(({controls}, id) =>
    controls.some(c => c.key === 'NoteText' && c.window !== id && c.value === ''), first);
} finally {
  await context.close();
}
```

`ready()` 自动连接虚拟桌面的应用窗口。页面刷新或重新打开窗口后，同一个客户端再次调用
`ready()` 即可。当桌面有多个应用时，传入 `{canvas: selector}` 定位应用画布。
客户端通过页面发送鼠标和键盘输入，通过应用画布读取 egui 状态。
`ready()` 会区分首帧超时和应用报告的启动错误。
自定义启动页可在 `#status` 上设置 `data-startup-error`，
将失败阶段或诊断信息传给客户端。
支持指针观测时，客户端会先移动鼠标并核对 egui 的悬停结果。控件被遮挡时会报错，鼠标不会按下。
`fill()` 点击后还会确认目标文本控件获得焦点，再发送修改文字的按键。

使用 `VirtualDesktopPage` 操作桌面图标、应用窗口和 egui 控件。
关闭主窗口后，可以点击同名桌面图标恢复。
同一桌面可同时运行多个包。要让测试使用独立服务，分别运行 `i2app run -p 0`，让系统分配不同端口。

每个 Agent 使用独立 BrowserContext 和页面。同名控件使用
`byKey(key, {windowId})` 或 `control(role, name, {window: title})` 限定范围。输入通过浏览器鼠标和键盘发送，
观察桥接没有业务数据修改方法；未启用的重置接口不会出现。

预装应用名称随浏览器语言显示中文或英文。右键点击桌面空白处可以打开文件管理器或系统设置，
右键点击 Dock 空白处可以打开任务管理器、应用管理器或切换剪贴板连接。
右键点击桌面或 Dock 上的应用图标可以打开、还原、最小化或关闭该应用。预装应用不可卸载。

同一桌面页的应用共享文本和图片剪贴板。悬停在 Dock 右侧的剪贴板图标上可查看连接状态，
点击图标或进入「系统设置 → 安全」可以切换连接。支持该接口的浏览器默认开启，使用系统剪贴板受浏览器权限限制。
用 `i2app run --no-system-clipboard` 启动时，每个页面默认只使用自己的内存剪贴板，便于并行验证。
控件坐标使用 egui 点；
Canvas 不应有 CSS 变换或边框。`ready` 表示 egui 已产生输出，业务异步状态须另行等待。
通用桌面用于开发阶段的快速回归。最终验收应在相应平台的虚拟机或实体机进行，
验证应用实际使用的系统权限、窗口管理、全局快捷键、屏幕采集和系统剪贴板。

## 5. 已有 Web 宿主与重置

已有页面可以使用 `web::launch(AppCreator)` 或自有 Canvas 的
`web::launch_on(canvas, options, AppCreator)`。
已有 WebRunner 则只启用 `web`，自行安装并保留 `BrowserSession` 与 `AgentBridge`。

启动器将 App 直接交给 eframe，保留 `logic`、输入处理、绘制和其他生命周期方法。
页面 shell 处理加载提示、启动错误和卸载；重复启动会报错并保留已有应用。
导出的 `launch.mjs` 提供 `mount(start)`。启动回调将收到的参数对象传给宏生成的
`start` 并返回 `WebApp`。Virtual Desktop 会在重置时再次调用该回调。
停止或退出页面时会释放渲染器和桥接。自定义加载界面可传入 `{status: null}`。

生成的页面默认提供重置。Virtual Desktop 释放当前实例后再次调用同一个 `AppCreator`，
新实例有独立的 egui 内存。桌面中的应用重置会保留页面共享文件及剪贴板，刷新整个桌面会重建会话。
独立网页重置时，新实例有自己的内存剪贴板。
在启动地址加 `?observe` 可关闭重置。客户端的 `reset()` 会等待重置后的首帧。
旧版接入中的 `enable_reset()`、`take_reset_request()` 和手写重置逻辑可一并删除。

图标或自绘控件使用 egui 的名称、`labelled_by` 和 `widget_info` 补充语义。
`widget_info` 回调只构造信息，避免重新读取 Context 导致锁重入。
