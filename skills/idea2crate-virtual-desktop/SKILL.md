---
name: idea2crate-virtual-desktop
description: 为已有 egui 应用接入或更新 Idea2Crate Virtual Desktop，构建浏览器演示，用隔离的浏览器会话执行真实输入回归。
---

阅读应用仓库的项目规则，找到已有的 eframe 工厂、原生和网页入口及平台适配器。在 [Idea2Crate 主仓库](https://github.com/Idea2Crate/Idea2Crate)中查看项目选定版本的 `crates/idea2crate-virtual-desktop/docs/quick-start.md`。改宿主、CLI 或内置应用时还要阅读同一提交的 `docs/project.md`。

## 对齐版本

公开演示的启动器、宏和 CLI 必须来自同一个已发布提交。同步修改清单、锁文件及 CI 对应目标平台的归档摘要。运行 `i2app --version` 前，核对配套校验文件和安全报告中适用的签名。

宿主和应用分别采用[语义化版本 2.0.0](https://semver.org/lang/zh-CN/)，预发布加 `-alpha.1` 等后缀。桌面协议和包格式各有自己的兼容版本。

## 共用应用入口

1. 原生和浏览器共用一个 eframe `AppCreator` 和初始化流程。构造函数、共享界面和业务逻辑中不要写 WASM 或虚拟桌面的 `cfg` 分支与运行时探测。由宿主选择能力。目标选择留在入口，系统调用放到项目已有的平台目录，通用代码随功能组织。
2. 编译到 `wasm32-unknown-unknown`。用到 `std::fs` 或 `std::thread` 时准备配套标准库，给 Cargo 传入 `--config "$(i2app cargo-config)"`，保留共享代码里的标准调用。各应用界面在独立 Worker 执行，耗时任务使用 Rust 后台线程。支持范围见快速入门。
3. 原始 WASM 可直接传给 `i2app run`、`pack` 或 `export-site`。实时文件用 `run --mount`，分发资源用 `pack --copy` 或 `export-site --copy`，沿用应用原有相对路径。
4. 独立窗口使用 egui 延迟视口，文字提示使用宿主提供的 `desktop::tooltip(&response, text)`。窗口装饰、留白、堆叠、输入和焦点问题在宿主修复。禁止在业务中补画浏览器专用界面或额外维护命中区域和焦点。
5. 标准 egui 菜单和状态界面复用共享实现。不得为某个系统功能新增虚拟桌面专用的宿主分支、适配器或注册路径。需要单独接入的原生菜单、菜单栏和托盘图标在原生平台验收。

## 验证交互

- 用与 CLI 匹配的版本重新构建，用 `i2app run -p 0` 启动。并行构建各用独立进程。使用临时数据和同一版本的 `/client.mjs`，通过 `new VirtualDesktopPage(page)` 操作页面。并行测试各用独立 BrowserContext。
- 使用名称和图标打包，从桌面或 Dock 重新打开。英文 Dock 的无障碍名称为 `<app name> in Dock`。内置记事本和系统设置也遵循此流程。
- 发布完整桌面用 `i2app export-site --desktop app.i2app --no-system-clipboard -o site`。单个输入省略桌面选项会生成独立页面。先核对 CLI 帮助。支持 `--no-open` 时，普通包自动打开，`--no-open` 只修饰紧随的一个包，`--open` 只启动内置应用。用普通静态服务器在部署子路径验证启动窗口、按需加载、临时安装、跨应用输入和刷新重置。
- 在小子窗口验证完整提示和点击穿透。保持指针静止，遮住控件或关闭窗口，确认提示消失。涉及截图时再开一个应用，提示可见时分别取消和完成截图，检查成图。
- 浏览器用于快速回归。各支持平台仍须在虚拟机或实体机上验证真实窗口堆叠、系统权限及应用使用的原生服务。

## 处理兼容性例外

如果现有兼容性缺口阻止构建、启动或运行，先说明具体操作、缺口和最小临时措施。取得人工对该措施的明确同意后，才可在消费项目的宿主或适配器内让浏览器跳过不支持的操作。不得借此为虚拟桌面单独实现一套功能。

在消费项目文档记录行为、原因、受影响路径与移除条件。能够恢复共享流程后，先在相关宿主验证，再删除临时处理和例外记录。
