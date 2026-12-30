# Idea2Crate 开发指南

[主仓库](https://github.com/Idea2Crate/Idea2Crate)维护 Virtual Desktop 和可复用技能。贡献规则见 [AGENTS.md](../AGENTS.md)。独立应用各自维护项目说明、检查和发布流程。

## 从哪里改

| 目录 | 职责 |
| --- | --- |
| [Virtual Desktop](../crates/idea2crate-virtual-desktop/) | 共享 egui 控件观测、桌面会话和操作、浏览器启动器及 CLI |
| [启动宏](../crates/idea2crate-virtual-desktop-macros/) | 从 eframe 应用工厂导出 Web 入口，与启动器配套发布 |
| [文件对话框](../crates/idea2crate-file-dialog/) | 共享打开、另存为和目录枚举，平台适配器在任务完成时唤醒目标窗口 |
| [内置应用界面](../crates/idea2crate-ui/) | Rust 应用的多语言标签和无障碍标识。桌面外壳使用 `i18n.mjs` |
| [记事本](../examples/notes/) | 原生和浏览器共享界面、文件选择与 `std::fs` 的示例 |
| [系统设置](../apps/system-settings/) 和[桌面工具](../apps/desktop-tools/) | 分别打包的系统设置、任务管理器、应用管理器和文件管理器，按权限调用桌面接口 |
| [浏览器测试](../tests/browser/) | 用真实 CLI 和应用包跑交互，`fixtures/startup-failure/` 覆盖构造失败和嵌套 JS 模块 |
| [技能](../skills/) | [项目初始化](../skills/idea2crate-repo-setup/SKILL.md)与[桌面接入](../skills/idea2crate-virtual-desktop/SKILL.md) |

## 宿主与应用边界

以下路径相对 [Virtual Desktop 库](../crates/idea2crate-virtual-desktop/)。

- `src/observe.rs` 和 `src/desktop.rs` 提供共享接口。`src/platform/` 选择原生或浏览器实现，处理截图、剪贴板、指针和提示。原生后端读取 egui 画布。
- `src/platform/browser/` 管理启动、桥接、视口和窗口合成，通过 `web` 导出浏览器接口。`assets/` 放随包交付的 HTML 和 JS，`sysroot/` 实现 WASM 的 `std::fs` 和 `std::thread`。构建入口为 [sysroot/build.py](../crates/idea2crate-virtual-desktop/sysroot/build.py)。
- `src/bin/i2app/` 下的 `package/` 读写包，`desktop.rs` 组装桌面和应用清单，`embedded.rs` 提供共享运行时。`serve/` 按需读取包和实时挂载，处理 HTTP 响应头及 Range 请求。`site/` 写出带内容摘要的相对路径和静态站点入口。移动源码时保持 `/client.mjs`、`/launch.mjs` 和引用的模块网址稳定。CLI 旁的 `apps/` 装预置包，仓库的 `apps/` 存放源码。

桌面页面管理输入、窗口、工作区和剪贴板，监测应用是否失去响应。每个应用的 Worker 按需绘制到 OffscreenCanvas。背景画布绘制壁纸和快捷方式。`workspace-capture.mjs` 负责截图授权、收集帧和按堆叠顺序合成可见窗口，和应用图标共用 RGBA 校验。

文字提示调用 `desktop::tooltip(&response, text)`，由宿主在桌面范围内排版。独立浮层继续用 egui 延迟视口。宿主支持 `with_mouse_passthrough` 和 `ViewportCommand::MousePassthrough`。兼容已有的 `X11WindowType::Tooltip` 视口，需指定位置、大小、`with_active(false)` 和鼠标穿透。

文件管理器和文件选择器共用目录枚举。桌面向应用文件系统请求目录项，打开文件时把工作区路径作为 egui 文件输入交给记事本。原生选择器使用 rfd，单应用静态页面使用 egui。浏览器库不依赖消费项目的清单、原生服务、构建命令或额外启用的 Cargo 特性。应用选择兼容的 egui 来源。

### 文件、缓存与隔离

- HTTP 服务只接受 GET 和 HEAD，从存储模式的 ZIP 或只读挂载按范围传输，访问日志写入标准错误。实时挂载生成清单时读取当前大小，内容不走 HTTP 缓存。
- 包和命令行挂载按应用写时复制。线程版标准库先读取路径与大小清单，应用 Worker 和 Rust 后台线程按需请求字节范围。每页复用清单、图标、包文件片段及编译后的 WASM。
- 浏览器可缓存应用脚本。刷新后工作区和临时安装重置，重新加载元数据和资源网址。安装本地包使用 Service Worker，要求 HTTPS 或回环地址。同源应用可接触工作区，只运行可信包。

## 构建与测试

内置图标的源文件为 SVG。归档、Pages 与浏览器测试用锁定的 `resvg` 生成 `target/desktop-icons/*.png`。手动打包前运行 `cargo run --release --locked -p virtual-desktop-tools --example icons`。渲染库仅用于开发构建。文档截图和动图使用[独立资源站](https://idea2crate.github.io/assets/)的版本化地址，维护图集无需运行产品 CI。

开发使用 [Rust 工具链](../rust-toolchain.toml)、Node.js 24、Python 3.11 及以上和 pre-commit 4.7.0。`wasm-bindgen` CLI 版本须匹配 `Cargo.lock`，打包另需 cargo-about 0.9.2。宿主库是默认成员，独立应用用 `-p` 或 `--workspace` 显式构建。

当前源码的 Rust 下限及应用共用的 egui、eframe、WASM 依赖在[工作区清单](../Cargo.toml)统一声明。升级时一起检查启动宏、内置应用和消费方的公开类型。

安装钩子用 `pre-commit install`。已有 `core.hooksPath` 时使用原工具的集成方式，保留安全检查和已有钩子。[本地检查](../.pre-commit-config.yaml)涵盖格式、WASM 和原生 Clippy、凭据模式及其回归。凭据检查脚本只需 Python 3.9 及以上标准库，不能替代 GitHub 密钥扫描和推送保护。Ubuntu 的 [verify](../.github/workflows/ci.yml) 是合并必需检查。

在仓库根目录按顺序执行，先用普通 WASM 构建。浏览器依赖和 Chromium 的准备步骤见上述 CI。所有构建使用默认 `target/`。

```sh
pre-commit run --all-files
cargo check --locked --workspace --lib --all-features
cargo check --release --locked -p virtual-desktop-notes
cargo clippy --release --locked -p virtual-desktop-notes -p virtual-desktop-tools -p virtual-desktop-system-settings --target wasm32-unknown-unknown -- -D warnings
cargo build --release --locked -p idea2crate-virtual-desktop --features cli --bin i2app
cargo build --release --locked -p virtual-desktop-notes -p virtual-desktop-system-settings -p virtual-desktop-tools -p virtual-desktop-startup-failure --target wasm32-unknown-unknown
npm test --prefix tests/browser
cargo package --list -p idea2crate-virtual-desktop
```

测试从原始 WASM 生成绑定和单文件包，覆盖本地运行、无构建工具的隔离目录、子路径静态导出、拖放安装、应用切换和刷新重置。然后按[标准库说明](../crates/idea2crate-virtual-desktop/docs/quick-start.md#用标准库读写挂载文件)重建记事本，运行文件测试。

```sh
node tests/browser/stdlib-fs.mjs target/release/i2app target/wasm32-unknown-unknown/release/virtual-desktop-notes.wasm
```

将线程版内置应用放入 CLI 旁的 `apps/`，在 `i2app run --open notes` 或导出的记事本演示站上用 `node tests/browser/shared-files.mjs URL` 验证按需启动、文件搜索、跨应用打开文件、独立窗口、纵向调整、标签隔离、刷新和无 HTTP 写入。

验证完整站点时再传入首页网址，例如 `node tests/browser/shared-files.mjs http://127.0.0.1:8765/Idea2Crate/examples/notes/ http://127.0.0.1:8765/Idea2Crate/`。测试从首页打开桌面，按实际版本和源码提交核对发布说明与安全报告。

## Virtual Desktop 发布

更新 [Rust 工具链](../rust-toolchain.toml)时，同步核对[构建脚本](../scripts/build-virtual-desktop.sh)的官方 `rust-src` SHA-256 和[标准库构建器](../crates/idea2crate-virtual-desktop/sysroot/build.py)的编译器提交号。源码版与已发布版本可使用不同编译器。每份发布说明用 `Rust X.Y.Z` 标出随包标准库的版本。Pages 和归档中的 `COMPATIBILITY.md` 据此自动生成兼容性表，旧版说明保留原值。正式签名前还会比对本版说明和实际构建。

1. 版本 PR 同步启动器、宏、锁文件和[中文快速入门](../crates/idea2crate-virtual-desktop/docs/quick-start.md)与[英文快速入门](../crates/idea2crate-virtual-desktop/docs/quick-start.en.md)中的 SDK 和 eframe 示例。文档检查会核对两个示例的依赖与 CLI 标签。手写 `docs/releases/VERSION.md` 和 `VERSION-security.md`，使用发布标签链接到英文指南和对应安全报告。
   每版都按[中文指南](../README.md)和[英文指南](../README.en.md)试用演示、本机运行和导出命令，核对[Wiki 首页模板](wiki/Home.md)。用法变化时同步更新相关文档和配图，纯版本更新无需重写指南。在验收评论里说明核对结果。能用静态图说明的场景只用静态图，需要展示操作顺序时可附短动图，保留文字说明。
   [文档检查](../scripts/desktop-docs.py)随 Pages 和归档构建执行。首页下载指向已公开版本列表，说明和源码指向构建提交，避免新标签创建前断链。[归档工作流](../.github/workflows/virtual-desktop-archives.yml)在无发布凭据的情况下检查两个包、应用、许可、标准库和 CLI 版本。PR 和本地 macOS 包使用临时签名。
2. 获得发版授权后，在已审查的 `main` 上手动运行归档工作流。核对任务的完整提交后，由指定审核人批准仅限 `main` 的 `release` 环境。只有签名步骤可读加密 PKCS#12 和口令，分别存于 `MACOS_SELF_SIGNED_P12_BASE64` 和 `MACOS_SELF_SIGNED_P12_PASSWORD`。缺失或身份不符时停止。轮换证书必须评审指纹变更并写入发版说明。
3. 只取本次成功运行的 `i2app-linux-x64` 和 `i2app-macos-arm64`。逐包核对 SHA-256，在对应平台解压并运行 `bin/i2app --version`。macOS 另执行 `bash scripts/sign-virtual-desktop-macos.sh --verify PATH_TO_I2APP`。
4. 用同一提交发布两个归档和两份校验文件。重新下载并核对公开文件、在线桌面的五个内置应用、记事本交互、发布与安全链接。禁止替换已公开文件。

本地试打包时使用空目录。离线构建前准备好依赖缓存和固定版本的官方 `rust-src` 压缩包，设 `CARGO_NET_OFFLINE=true` 和 `RUST_SRC_ARCHIVE`（归档的绝对路径）。脚本对本地和在线来源使用同一个 SHA-256。执行 `bash scripts/build-virtual-desktop.sh archive target/virtual-desktop-archives`。用 `pages` 模式构建[演示站点](../crates/idea2crate-virtual-desktop/docs/static-site.md)，再通过本机回环 HTTP 预览。Pages 在 PR 上只构建，主分支构建成功后可部署到 `github-pages`。

### 可选的 crates.io 打包预演

只在临时副本里将库和宏的清单设为 `publish = ["crates-io"]`，让 Cargo 用临时注册表一起解析尚未发布的宏。离线核验可能提示宏缺少哈希，因此需另行验证解压结果。

```sh
cargo package --locked --no-verify -p idea2crate-virtual-desktop -p idea2crate-virtual-desktop-macros
```

从 `target/package/` 解出两份包，检查许可和浏览器资源。在库和独立消费项目中临时用 `[patch.crates-io]` 指向解出的宏。在库中执行 `cargo update -p idea2crate-virtual-desktop-macros` 和 `cargo build --locked --features cli --bin i2app`。消费方启用 `launcher` 后检查同一 `AppCreator` 的原生和 WASM 构建，用解出的 CLI 打包，验证 `run` 和子路径 `export-site` 的交互。预演不授权发布 crate。

## 技能验证

技能只能引用自身随附的资源，不得依赖相邻工作区或消费方清单。修改后运行随助手提供的技能校验器，用下列场景检查指导是否可执行。文档和模板无需新增措辞测试。

- 桌面接入要覆盖共享工厂和确有兼容性缺口的例外流程。
- 项目初始化要覆盖新项目、已有项目和普通开发。仅人工明确调用时执行。不得擅改分支保护或现有钩子。
