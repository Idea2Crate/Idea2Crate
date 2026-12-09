# Idea2Crate Virtual Desktop 静态站点产物

`export-site` 将应用和 Virtual Desktop 启动页写到一个静态目录。发布时保留整个目录的结构，
站点从根 `index.html` 打开。导出命令和 GitHub Pages 部署步骤见[快速入门](quick-start.md#导出到-github-pages)。

## 文件说明

| 文件 | 用途 |
| --- | --- |
| `index.html` | 站点入口，通过 iframe 加载应用页面，并将站点 URL 的查询参数传给它。 |
| `site-isolation.mjs` | 静态站点的 Service Worker，仅在导出目录的 URL 范围内补充跨源隔离响应头。 |
| `application.html` | Virtual Desktop 为 WASM 或 JS 入口生成的应用页，提供 `<canvas>`，加载应用的 JS 模块。 |
| `launch.mjs` | 保留 `start()` 返回的应用实例，显示启动错误，在页面离开时释放实例。 |
| `client.mjs` | Agent 和自动化测试可导入 `VirtualDesktopPage`，观察控件并发送浏览器输入。 |
| `app.js`、`app_bg.wasm` | 普通 `wasm-bindgen` 构建的 JS 绑定和 WASM。绑定附带的 `app_bg.js` 和 `snippets/` 保留原相对路径。 |
| `app.js`、`app.wasm` | Emscripten 构建的 ES 模块和 WASM，由 Emscripten 模块工厂初始化。 |
| `app.data` | Emscripten 通过 `--preload-file` 生成的可选资源包，由应用绑定加载到该运行实例的文件系统。 |
| `files/` | `.i2app` 中的资源文件，以及导出时通过 `--copy` 添加的文件，按应用逻辑路径保存。 |
| `mounts.json`、`mounts.mjs` | 挂载路径、大小和清单读取脚本。Virtual Desktop 从包内和本次导出添加的文件生成清单。 |
| `emscripten.mjs` | Emscripten 的运行时初始化脚本。 |
| `version.json` | 由 WASM、JS 入口或 `.i2app` 导出时提供的包元信息，包括入口文件、格式版本以及可用的构建版本。 |
| `.nojekyll`、`LICENSE.txt` | 分别用于让 GitHub Pages 从分支直接发布静态文件，以及随站点分发 Virtual Desktop 的许可证。 |

`app` 代表构建产物的文件名。导出目录包含对应运行时的一组绑定和可用的可选资源。

## 浏览器加载顺序

1. 浏览器打开 `index.html`。页面已经处于跨源隔离时，直接在 iframe 中加载应用页。
   否则，浏览器注册导出的 Service Worker 并在接管后自动重载一次，再加载应用页。
   Worker 的作用域是导出目录，例如 GitHub Pages 的 `/repository/`。应用和桌面的会话数据保存在页面内存。
2. `application.html` 导入 `launch.mjs` 和应用 JS。普通 WASM 由 `wasm-bindgen`
   初始化。使用新版线程标准库的 Web 应用在 `start()` 前仅加载挂载清单。
   Rust 工作线程首次读取时从 `files/` 请求所需字节范围。静态服务器可返回完整文件作为回退。
   旧版或单线程标准库在启动时下载挂载内容。应用修改挂载文件时使用当前实例的内存副本，
   页面重新加载时从发布的资源重建。
3. Emscripten 分支调用 `emscripten.mjs`。脚本根据 `mounts.json` 下载文件，
   在运行时启动钩子中写入虚拟 `/workspace`，并把它设为工作目录。例如
   `files/assets/model.bin` 对应 `/workspace/assets/model.bin`。应用的 `std::fs`
   操作使用该实例的文件系统，重新加载页面会从发布的初始文件重建。
4. `launch.mjs` 等待 `start()` 返回并保留应用实例。自动化客户端可以随后连接应用。

Emscripten 路径处于实验阶段，兼容产物的要求及 eframe 渲染限制见
[实验性 Emscripten 加载](quick-start.md#实验性-emscripten-加载)。

## 已有应用站点

从 WASM 或 Web JS 入口指定 `--name` 导出时，Virtual Desktop 生成 `site/index.html` 及下载和资料链接，
并把绑定和嵌套模块写入按内容命名的 `site/app-…/pkg/`，让页面更新后能请求同一版本的 JS 和 WASM。
演示页并行请求启动器、JS 绑定和 WASM，并与普通应用页共用启动器的 WASM 编译流程。
Virtual Desktop 在生成绑定时使用 `--split-linked-modules`，让通过 `wasm_bindgen::link_to!` 引用的
Worker 脚本保留独立文件及相对路径。模型等数据文件可通过 `--copy` 复制到站点。
线程版 Rust 标准库依赖的 `i2app-threads.mjs` 由 Virtual Desktop 宿主提供。新打包的应用不写入这份运行时，
运行和静态导出时由宿主在绑定所引用的相对地址提供。默认的 Service Worker
支持 GitHub Pages 等静态托管。使用已有 Worker 或直接设置隔离响应头时，可传
`--no-service-worker`。详见[线程版构建和托管要求](quick-start.md#用-rust-线程执行后台任务)。

已有网页目录须包含 `index.html`。直接导出该目录，或先打包再导出时，
应用页和资源保存在 `site/`，由根 `index.html` 加载。
