# Idea2Crate Virtual Desktop

[English](https://github.com/Idea2Crate/Idea2Crate/blob/main/README.en.md) · [快速入门](docs/quick-start.md) · [记事本示例](../../examples/notes/) · [在线体验](https://idea2crate.github.io/Idea2Crate/examples/notes/)

用同一套 Rust 界面在浏览器演示应用、观察 egui 控件并通过鼠标和键盘测试交互。宿主管理桌面、窗口、内存剪贴板和可选重置。应用负责业务、测试数据和原生服务。库不依赖具体应用或编辑器，采用 Git 依赖，尚未发布到 crates.io。

当前源码要求 Rust 1.101.0 或更新版本，应用和 SDK 共用 egui/eframe 0.38.1。升级时同时更新启动宏和 CLI。已发布的版本请查阅[对应标签的接入说明](docs/quick-start.md#2-在自己的项目接入)。

## 打包与运行

`launcher` 从普通 eframe 工厂导出 WASM 的 `start()`。见[记事本入口](../../examples/notes/src/main.rs)。`cli` 提供 `i2app`。从原始 WASM 打包或直接运行时，PATH 中的官方 `wasm-bindgen` 必须与项目锁文件匹配，也可用 `--wasm-bindgen` 指定路径。

```sh
cargo build --release --lib --target wasm32-unknown-unknown
i2app pack target/wasm32-unknown-unknown/release/my_app.wasm -o target/my_app.i2app
i2app run target/my_app.i2app
```

打开命令打印的回环网址。包内含入口、处理后的 WASM、JS 模块和 `version.json`，可用 `unzip -l` 查看。省略 `-o` 时在输入文件旁生成同名包。开发时可以直接 `run` 原始 WASM，在内存生成绑定，或配置 [Cargo runner](docs/quick-start.md#用-cargo-run-启动)。

- `run` 和桌面模式的 `export-site` 默认打开命令行上的普通包。用 `--no-open 包路径` 只添加一个包，用 `--open notes` 启动内置记事本。参见[指定启动应用](docs/quick-start.md#指定启动应用)。
- CLI 旁 `apps/` 中的五个内置应用受保护。带安装信息的普通应用可以在当前页面卸载。无安装信息的包随服务会话提供。
- `run --mount` 只读挂载实时文件，`pack --copy` 和 `export-site --copy` 将资源复制到输出。参数可重复，格式为 `源路径:应用路径`。命令行资源优先于包内同路径文件。
- 普通 Web 构建通过 `files/` 读取资源。用 `i2app cargo-config` 选择配套标准库后可直接调用 `std::fs` 和 [`std::thread`](docs/quick-start.md#用-rust-线程执行后台任务)。挂载文件修改只写入应用内存。同一桌面页共享 `/workspace` 下的非挂载文件，刷新清空。
- `i2app export-site -o site` 导出完整桌面。用 `--desktop app.i2app` 加入一个应用，或直接列出多个包。单个输入省略桌面选项时导出独立预览。详见[静态站点](docs/static-site.md)。

## 窗口、截图与提示

独立预览在一块画布绘制应用及其 egui 窗口。完整桌面负责管理应用、快捷方式和 Dock。用 `show_viewport_deferred` 创建独立窗口，用标准命令拖动、调整大小和激活。对子窗口的文字提示调用 `desktop::tooltip(&response, text)`，由宿主在桌面范围排版，避免小窗口裁剪。

`desktop::request_capture(&ctx)` 返回可取消的截图请求，结果包含像素和按绘制顺序排列的窗口目标。独立预览只读本应用可见层。完整桌面在分享其他窗口和壁纸前请求授权，用户可在「系统设置 → 安全」修改。窗口按边界命中，弹层和阴影参与合成，不单独作为目标。

`pack --icon app.png` 指定安装器、桌面和 Dock 共用的图标，建议用透明留白的正方形 PNG，最大 512 KiB。运行时用根视口 `egui::ViewportCommand::Icon` 更新，`Icon(None)` 或退出后恢复包图标或初始默认图标。

## 已有 Web 宿主

默认启动器在创建应用前绑定桌面会话，管理 WebRunner、主窗口和应用生命周期。窗口名优先使用 `application-name`，缺失时用页面标题。自定义画布和 WebOptions 可用 `launch_on`。自建页面可用 `launch.mjs` 的 `mount(start)` 传入工厂回调。回调向生成的 `start` 转发参数并返回 WebApp，重置时可再次调用。停止或离开页面会释放实例。传入 `{status: null}` 可自行显示加载状态。

已有 WebRunner 时只启用 `web`，在创建回调中安装观察桥。将 `bridge` 保存在 Web 入口或外层适配器，直至页面退出。

```rust,ignore
let session = idea2crate_virtual_desktop::BrowserSession::install(&cc.egui_ctx);
let bridge = idea2crate_virtual_desktop::web::AgentBridge::install(&cc.egui_ctx, &session)?;
```

同一 Context 重复安装会复用已有状态。观察桥启用无障碍输出，自动解析窗口关系和控件矩形，无需逐帧注册、分配窗口 ID 或复制业务状态。使用 `labelled_by` 和 `accessible_name` 标注无名控件，自绘区域提供含控件信息的标准 Response。

观察桥将复制、剪切、粘贴及 TextEdit 快捷键接到实例剪贴板。图片使用 `Context::copy_image` 和 `Event::PasteImage`，菜单可发送 `ViewportCommand::RequestPaste`。销毁观察桥会释放监听器。生成的页面支持重建应用实例以重置 egui 和剪贴板，外层桌面仍保留。加 `?observe` 可关闭重置。手动安装的观察桥只提供观测和剪贴板隔离。

## 浏览器测试接口

使用同一版本的 `/client.mjs` 和独立 BrowserContext，按[记事本交互示例](docs/quick-start.md#4-agent-用正常浏览器输入操作)运行。每个页面保留一个观察桥。只读的 `window.idea2crateVirtualDesktop` 暴露 `version`、`snapshot()` 和可选的 `reset()`，没有直接改写业务或合成点击的接口。

- `ready()` 等待 egui 首次输出。刷新页面后重新调用。异步业务和画面呈现需单独等待。多应用时传入 `{canvas: selector}`，按 `data-app-id` 选择画布。
- 用 `byKey(key, {windowId})` 定位带 AccessKit 标识的控件，或用 `control(role, name)` 按角色和名称查找。每次操作从新快照定位，再发送浏览器输入。找不到、重名、禁用、超出视口分别报错。重名时限定窗口，视口外控件先通过应用滚动显示。
- 拖动失败会释放鼠标，失焦取消当前手势。`settle()` 在浏览器测试默认超时内等待两个动画帧。
- 当前观察协议版本为 2（`schema_version`）。用 egui 点表示 `[左, 上, 右, 下]`。CSS 位置等于画布内容原点加上点坐标乘 `zoom_factor`，无需乘设备像素比。画布应无边框、无 CSS 变换。窗口和控件 ID 只在当前实例有效。
- 快照按可用性记录父节点、所属窗口、焦点、禁用、选中、混合、展开、文本、数值与范围。省略 TextRun 字形节点。父子关系可能含无控件条目的结构节点。角色使用协议枚举，未知角色映射为 `Other`。
- 客户端忽略未知新增字段和角色。破坏性变更须更新协议版本。Rust 兼容性另按 crate 版本管理，观察结构允许扩展，内部状态保持私有。

[仓库浏览器套件](../../docs/project.md#构建与测试)使用编译好的 CLI，验证真实输入、DPR 1 和 2 的并行会话、启动错误、清理与模块导入。可用 `CHROMIUM_EXECUTABLE` 指向已有 Chromium。消费方负责业务测试和网络夹具。浏览器上下文只隔离浏览器状态。原生窗口、权限和系统 I/O 仍须逐平台在虚拟机或实体机验收。

[MIT 许可](LICENSE)。最初提取的代码版权归 Snip2Pin 贡献者。
