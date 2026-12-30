# 在虚拟桌面运行记事本

[English](README.en.md) · [在线体验](https://idea2crate.github.io/Idea2Crate/examples/notes/) · [完整接入步骤](../../crates/idea2crate-virtual-desktop/docs/quick-start.md)

记事本在原生和浏览器共用 [`create_app()`](src/main.rs)、[编辑界面](src/app.rs)、文件选择接口和 `std::fs`。原生入口调用 `eframe::run_native`，WASM 入口启用 `launcher` 并导出 `start()`。原生运行只需在仓库根目录执行 `cargo run --release --locked -p virtual-desktop-notes`。

## 构建并运行 Web 版

在仓库根目录[构建 CLI 和线程标准库](../../crates/idea2crate-virtual-desktop/docs/quick-start.md#从源码构建线程版)。核对 `wasm-bindgen` 版本后，再从 SVG 生成图标并打包记事本。

```sh
cargo tree --locked --target wasm32-unknown-unknown -i wasm-bindgen --depth 0
wasm-bindgen --version
```

两者版本应完全一致。构建时使用仓库锁定的 Rust 和 `wasm32-unknown-unknown` 目标。

```sh
cargo run --release --locked -p virtual-desktop-tools --example icons
cli=./target/release/i2app
wasm=target/wasm32-unknown-unknown/release/virtual-desktop-notes.wasm
cargo build --release --locked -p virtual-desktop-notes --target wasm32-unknown-unknown \
  --config "$("$cli" cargo-config)"
"$cli" pack "$wasm" --app-id org.idea2crate.notes --name Notes --app-version 0.1.0 \
  --icon target/desktop-icons/notes.png -c examples/notes/example.txt:example.txt -o target/web/notes.i2app
"$cli" run target/web/notes.i2app -p 0 --no-system-clipboard
```

打开终端打印的回环地址，记事本会在桌面上启动。换机运行只需匹配平台的 CLI 和 `notes.i2app`。服务启动时索引应用包，按请求从磁盘读取内容。

- 「新建」打开独立空白文档，悬停在它的工具栏按钮上可验证跨窗口提示。
- 「打开」在完整桌面调用宿主文件选择器，原生版调用系统对话框。包内含 `example.txt`。从文件管理器双击文本文件时，宿主通过 egui 文件输入传入工作区路径。
- 未命名文档先「另存为」。打开或保存后标题显示文件名，后续「保存」更新该文件。
- 用 Ctrl+F 查找正文，按 Enter 选中匹配文字。Ctrl+G 和 Ctrl+Shift+G 分别跳到下一处和上一处，Esc 收起查找栏。编辑器沿用 egui 的选择、复制、粘贴和撤销操作。macOS 用 ⌘ 代替 Ctrl。

要试用本地挂载，停止服务，在同一终端和仓库目录准备一份测试用 `draft.txt`，运行 `"$cli" run "$wasm" --mount ./draft.txt:notes/draft.txt`。打开 `notes/draft.txt` 后保存，修改仅保留在当前实例中，刷新后重新读取源文件。
