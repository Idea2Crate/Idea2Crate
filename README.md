# Idea2Crate

[English](README.en.md) · [在线桌面](https://idea2crate.github.io/Idea2Crate/examples/notes/) · [下载 CLI](https://github.com/Idea2Crate/Idea2Crate/releases) · [快速入门](crates/idea2crate-virtual-desktop/docs/quick-start.md)

**Virtual Desktop 让 egui 应用在浏览器里共享桌面和文件。** 用 `i2app run` 本地调试，用 `i2app export-site` 导出静态站点。

| [共享文件](https://idea2crate.github.io/Idea2Crate/examples/notes/) | [截图识字](https://idea2crate.github.io/Snip2Pin/) |
| :---: | :---: |
| [![记事本已保存骑行路线，文件管理器选中了同一个 trip.txt](site/desktop.webp)](site/desktop.webp) | [![Snip2Pin 贴图中选中的两行文字已粘贴到记事本的出行清单](docs/images/snip2pin.webp)](docs/images/snip2pin.webp) |

- 在自动打开的记事本里写几行字，点「另存为」保存为 `trip.txt`。从 Dock 打开文件管理器，双击文件即可在记事本重开。
- 在 Snip2Pin 演示里从 Dock 打开记事本，写两行待办。用 Snip2Pin 框选两行，右键点贴图，选「其他操作」→「复制图中文字」，再粘贴回记事本。

点标题试用，点图放大。图中数据为虚构示例。每个标签页有独立的桌面，刷新会清空文件改动和临时安装的应用。

## 在本机运行

从发布页下载 Apple 芯片 Mac 或 Linux x86-64 的归档和同名 `.sha256` 文件。把 `ARCHIVE` 换成完整归档名。先校验，失败时停止。

```sh
shasum -a 256 -c ARCHIVE.sha256
tar -xzf ARCHIVE
cd virtual-desktop
./bin/i2app run --open notes -p 0 --no-system-clipboard
```

打开终端打印的本地网址。剪贴板只在页内共享。应用和桌面同源，只运行可信应用。macOS 版使用固定自签名证书，未经 Apple 公证。验签步骤和证书指纹见包内 `SECURITY.md` 或[对应版本的安全报告](docs/releases/)。

## 指定启动应用

`run` 和 `export-site` 默认打开每个普通参数指定的应用。每个 `--no-open` 只让紧随其后的一个包留在桌面，`--open` 用于内置应用。不指定应用时，桌面启动后没有打开的窗口。

```sh
./bin/i2app run a.i2app b.i2app --no-open c.i2app --no-open d.i2app
./bin/i2app export-site --open notes --no-system-clipboard -o site
```

第一条命令打开 A 和 B，C 和 D 可按需启动。第二条导出带记事本的完整桌面。单个包默认导出为独立应用，加 `--desktop` 可保留桌面。用 HTTPS 或本机回环 HTTP 提供整个目录。详见[导出到 GitHub Pages](crates/idea2crate-virtual-desktop/docs/quick-start.md#导出到-github-pages)。

| 想做什么 | 从这里开始 |
| --- | --- |
| 查找各版 CLI 配套的 Rust 编译器 | [标准库兼容性表](https://idea2crate.github.io/Idea2Crate/#rust) · 源码版可运行 `i2app sysroot list` |
| 将现有 egui 应用编译为 WASM，打包或发布演示 | [快速入门](crates/idea2crate-virtual-desktop/docs/quick-start.md) |
| 复用原生和网页端的界面、文件操作和多窗口 | [记事本源码](examples/notes/) · [系统设置](apps/system-settings/) |
| 在隔离页面中查找控件、输入和验证结果 | [浏览器测试接口](crates/idea2crate-virtual-desktop/) |
| 修改宿主、运行检查或报告问题 | [开发指南](docs/project.md) · [贡献指南](CONTRIBUTING.md) |

当前源码使用 Rust 1.101.0 和 egui/eframe 0.38.1。升级应用时，请按[接入指南](crates/idea2crate-virtual-desktop/docs/quick-start.md#2-在自己的项目接入)同步更新 SDK 和应用的 egui 依赖。使用发行包时，以对应标签的说明为准。

## 按项目使用技能

- [idea2crate-virtual-desktop](skills/idea2crate-virtual-desktop/SKILL.md) 指导接入、打包和测试浏览器桌面。
- [idea2crate-repo-setup](skills/idea2crate-repo-setup/SKILL.md) 只在人工明确调用时创建或更新项目规范。已有项目保留自己的 `AGENTS.md`、钩子和 CI。

例如，可以请助手「使用 $idea2crate-repo-setup 检查现有贡献规则，保留项目要求和所有检查，展示差异」。创建项目时给出目标用户、用途和首个可验证结果，说明是否仅创建本地文件。

安装时让技能安装器从 `Idea2Crate/Idea2Crate` 的已审查完整提交取出所需的 `skills/<技能名>`，放入目标仓库的 `.agents/skills/`。Codex 自带的 `skill-installer` 支持 `--repo`、`--path`、`--ref` 和 `--dest`，可直接下载归档。

每个工作区单独安装。保留随附的 `LICENSE`，更新前先检查本地修改。可在目标项目的 `.gitignore` 中加入 `/.agents/skills/idea2crate-*/`。项目自有技能仍可纳入版本管理。更新技能不会自动修改项目规则。
