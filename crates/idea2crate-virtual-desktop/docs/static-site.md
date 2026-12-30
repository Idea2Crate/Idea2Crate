# Idea2Crate Virtual Desktop 静态站点产物

[English](static-site.en.md) · [快速入门](quick-start.md) · [在线演示](https://idea2crate.github.io/Idea2Crate/examples/notes/)

`export-site` 将应用和 Virtual Desktop 启动页写到一个静态目录。发布时保留整个目录的结构，
站点从根 `index.html` 打开。导出命令和 GitHub Pages 部署步骤见[快速入门](quick-start.md#导出到-github-pages)。

## 完整桌面

`i2app export-site -o site` 导出与 `i2app run` 相同的桌面。内置应用来自 CLI 旁的 `apps/`。
传入多个包时默认使用桌面，只有一个输入时用 `--desktop` 选择桌面。`--open` 和 `--no-open` 也会启用桌面。所有资源使用相对地址，
可以把整个目录部署到仓库子路径。

- `index.html` 加载桌面入口和样式。`workspace.mjs` 根据 `catalog.json` 显示图标和 Dock，打开 `startup` 中指定的应用。其余应用的 JS 和 WASM 等用户启动时再加载。
- `apps/<应用 ID>/<内容摘要>/` 保存各应用的 JS、WASM、图标及文件。资源变化会生成新目录，避免新旧绑定混用。
- `site-isolation.mjs` 补充隔离响应头，重新校验导出根目录的入口、应用列表和运行时，并向当前页面请求临时安装的包资源。带内容摘要的应用目录沿用服务器缓存策略。
  传入 `--no-service-worker` 时由服务器提供隔离，浏览器本地安装不可用。建议为根目录文件设置 `Cache-Control: no-cache`，避免更新后浏览器沿用旧的启动配置。其他站点已有的 Worker 不会被替换。
- `--link` 添加的链接显示在桌面版本对话框里。公开文件复制到 `links/`。使用 `--no-system-clipboard` 可以默认断开系统剪贴板。

## 独立应用

只传一个应用且省略 `--desktop`、`--open` 和 `--no-open` 时，导出目录包含以下文件。

| 文件 | 用途 |
| --- | --- |
| `index.html` | 站点入口，包含应用画布、加载提示和可选的下载与资料链接。 |
| `site-isolation.mjs` | 静态站点的 Service Worker，仅在导出目录的 URL 范围内补充跨源隔离响应头。 |
| `launch.mjs` | 保留 `start()` 返回的应用实例，显示启动错误，在页面离开时释放实例。 |
| `client.mjs` | Agent 和自动化测试可导入 `VirtualDesktopPage`，观察控件并发送浏览器输入。 |
| `app.js`、`app_bg.wasm` | 普通 `wasm-bindgen` 构建的 JS 绑定和 WASM。绑定附带的 `app_bg.js` 和 `snippets/` 保留原相对路径。 |
| `files/` | `.i2app` 中的资源文件，以及导出时通过 `--copy` 添加的文件，按应用逻辑路径保存。 |
| `mounts.json`、`mounts.mjs` | 挂载路径、大小和清单读取脚本。Virtual Desktop 从包内和本次导出添加的文件生成清单。 |
| `links/` | 通过 `--link` 指定的本地公开文件。 |
| `version.json` | 由 WASM、JS 入口或 `.i2app` 导出时提供的包元信息，包括入口文件、格式版本以及可用的构建版本。 |
| `.nojekyll`、`LICENSE.txt` | 分别用于让 GitHub Pages 从分支直接发布静态文件，以及随站点分发 Virtual Desktop 的许可证。 |

`app` 代表构建产物的文件名。导出目录包含对应运行时的一组绑定和可用的可选资源。

### 浏览器加载顺序

1. 浏览器打开 `index.html`，并行加载 `launch.mjs`、应用 JS 和 WASM。
   应用使用 Rust 线程且站点缺少跨源隔离响应头时，启动器注册导出的 Service Worker，
   接管后重载一次。作用域是导出目录，例如 GitHub Pages 的 `/repository/`。
2. `wasm-bindgen` 初始化 WASM。线程版标准库在 `start()` 前仅加载挂载清单。
   Rust 工作线程首次读取时从 `files/` 请求所需字节范围。静态服务器可返回完整文件作为回退。
   旧版或单线程标准库在启动时下载挂载内容。应用修改挂载文件时使用当前实例的内存副本，
   页面重新加载时从发布的资源重建。
3. `launch.mjs` 等待 `start()` 返回并保留应用实例。自动化客户端可以随后连接应用。

### 公开演示页

从 WASM 或 Web JS 入口指定 `--name` 导出时，Virtual Desktop 将绑定和嵌套模块写入按内容命名的
`app-…/pkg/`，让页面更新后能请求同一版本的 JS 和 WASM。下载和资料链接可通过
`--download` 和 `--link` 添加到根 `index.html`。
Virtual Desktop 在生成绑定时使用 `--split-linked-modules`，让通过 `wasm_bindgen::link_to!` 引用的
Worker 脚本保留独立文件及相对路径。模型等数据文件可通过 `--copy` 复制到站点。
线程版 Rust 标准库依赖的 `i2app-threads.mjs` 由 Virtual Desktop 宿主提供。新打包的应用不写入这份运行时，
运行和静态导出时由宿主在绑定所引用的相对地址提供。默认的 Service Worker
支持 GitHub Pages 等静态托管。使用已有 Worker 或直接设置隔离响应头时，可传
`--no-service-worker`。详见[线程版构建和托管要求](quick-start.md#用-rust-线程执行后台任务)。
