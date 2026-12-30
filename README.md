# Idea2Crate

[![CI](https://img.shields.io/github/actions/workflow/status/Idea2Crate/Idea2Crate/ci.yml?branch=main&label=CI)](https://github.com/Idea2Crate/Idea2Crate/actions/workflows/ci.yml) [![License: MIT](https://img.shields.io/github/license/Idea2Crate/Idea2Crate)](LICENSE) [![Rust 1.101.0+](https://img.shields.io/badge/Rust-1.101.0%2B-b7410e?logo=rust)](Cargo.toml) [![CLI for Apple silicon and Linux x64](https://img.shields.io/badge/CLI-macOS%20arm64%20%7C%20Linux%20x64-2563eb)](https://github.com/Idea2Crate/Idea2Crate/releases)

[English](README.en.md) · [在线演示](https://idea2crate.github.io/Idea2Crate/examples/notes/) · [下载 CLI](https://github.com/Idea2Crate/Idea2Crate/releases) · [快速入门](crates/idea2crate-virtual-desktop/docs/quick-start.md) · [并行测试](tests/browser/parallel.mjs)

**用 Virtual Desktop 把 egui 应用做成网页演示，分享一个链接就能试用。** 同一个服务可以同时运行多个独立桌面，方便并行测试。

| [共享文件](https://idea2crate.github.io/Idea2Crate/examples/notes/) | [截图识字](https://idea2crate.github.io/Snip2Pin/) |
| :---: | :---: |
| [![记事本已保存骑行路线，文件管理器选中了同一个 trip.txt](https://idea2crate.github.io/assets/virtual-desktop/v1/desktop.webp)](https://idea2crate.github.io/assets/virtual-desktop/v1/desktop.webp) | [![Snip2Pin 贴图中选中的两行文字已粘贴到记事本的出行清单](https://idea2crate.github.io/assets/virtual-desktop/v1/snip2pin.webp)](https://idea2crate.github.io/assets/virtual-desktop/v1/snip2pin.webp) |

[演示配图](https://idea2crate.github.io/assets/)由独立站点提供。应用图标由 SVG 生成，运行下载包无需访问配图站。
| 在记事本里写几行字，点「另存为」保存为 `trip.txt`。从 Dock 打开文件管理器，双击文件即可重开。 | 从 Dock 打开记事本，写两行待办。用 Snip2Pin 框选两行，右键点贴图，选「其他操作」→「复制图中文字」，再粘贴回记事本。 |

点标题试用，点图放大。配图来自演示，使用虚构数据。每个标签页有独立的文件和剪贴板，刷新会清空更改和临时安装的应用。

## 在本机运行

运行现成应用无需安装 Rust。从[发布页](https://github.com/Idea2Crate/Idea2Crate/releases)下载 Apple 芯片 Mac 或 Linux x86-64 的归档和同名 `.sha256` 文件。把 `ARCHIVE` 换成完整归档名，校验失败时停止。

```sh
shasum -a 256 -c ARCHIVE.sha256 && tar -xzf ARCHIVE
```

macOS 版使用固定自签名证书，未经 Apple 公证。首次运行前，请按包内 `SECURITY.md` 或[对应版本的安全报告](docs/releases/)核对签名和证书指纹。

```sh
cd virtual-desktop
./bin/i2app run --open notes -p 0 --no-system-clipboard
```

打开终端打印的本地网址。应用和桌面同源，只运行可信应用。按 Ctrl+C 停止服务。

## 指定启动应用

`run` 和 `export-site` 默认打开每个普通参数指定的应用。每个 `--no-open` 只让紧随其后的一个包留在桌面，`--open` 用于内置应用。不指定应用时，桌面启动后没有打开的窗口。

```sh
./bin/i2app run a.i2app b.i2app --no-open c.i2app --no-open d.i2app
./bin/i2app export-site --open notes --no-system-clipboard -o site
```

第一条命令打开 A 和 B，C 和 D 可按需启动。第二条导出带记事本的完整桌面。单个包默认导出为独立应用，加 `--desktop` 可保留桌面。用 HTTPS 或本机回环 HTTP 提供整个目录。详见[导出到 GitHub Pages](crates/idea2crate-virtual-desktop/docs/quick-start.md#导出到-github-pages)。

## 在后台并行测试

多个 Agent 可以共用同一个本地服务。为每个任务创建独立的 Playwright `BrowserContext`，启动服务时加上 `--no-system-clipboard`，让剪贴板只在各自的页面内共享。

[入门示例](crates/idea2crate-virtual-desktop/docs/quick-start.md#4-agent-用正常浏览器输入操作)演示如何操作记事本。[并行测试](tests/browser/parallel.mjs)在三个会话里分别剪切和粘贴不同的文字，再重置其中一个，检查另外两个是否保留原文。原生窗口、系统权限和全局快捷键仍需在目标系统上验证。

## 开发指南

| 想做什么 | 从这里开始 |
| --- | --- |
| 查找各版 CLI 配套的 Rust 编译器 | [标准库兼容性表](https://idea2crate.github.io/Idea2Crate/#rust) · 本机查询用 `i2app sysroot list` |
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
