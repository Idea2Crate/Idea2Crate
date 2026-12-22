# Idea2Crate

[English](README.en.md) · [在线体验](https://idea2crate.github.io/Idea2Crate/) · [下载 Virtual Desktop 1.0.0-alpha.5](https://github.com/Idea2Crate/Idea2Crate/releases/tag/v1.0.0-alpha.5)

这里提供 Virtual Desktop、示例和可按需使用的开发技能。独立应用在各自的仓库维护，例如[截图置顶工具 Snip2Pin](https://github.com/Idea2Crate/Snip2Pin)。

## 在浏览器运行 egui 应用

打开[在线桌面](https://idea2crate.github.io/Idea2Crate/examples/notes/)，在记事本保存一份文档，再从文件管理器打开它。每个标签页都有独立的工作区，刷新会清空本次更改和临时安装的应用。

要在本机运行，请下载适合 Apple 芯片 Mac 或 Linux x86-64 的归档和对应的 `.sha256`，按[发布说明](docs/releases/1.0.0-alpha.5.md)校验、解压。在 `virtual-desktop` 目录运行以下命令，再打开终端打印的网址。

```sh
./bin/i2app run --open notes -p 0 --no-system-clipboard
```

用 `./bin/i2app export-site --open notes --no-system-clipboard -o site` 可将同一桌面导出到静态站点。要加入自己的应用，见[导出到 GitHub Pages](crates/idea2crate-virtual-desktop/docs/quick-start.md#导出到-github-pages)。

`run` 和 `export-site` 可以[指定启动应用](crates/idea2crate-virtual-desktop/docs/quick-start.md#指定启动应用)。运行 `i2app run a.i2app b.i2app --no-open c.i2app --open notes` 时，前两个包和内置记事本会自动打开。`c.i2app` 留在桌面上，按需启动。

桌面和应用共享同一来源，只运行可信的应用。macOS 版使用固定自签名证书，未经 Apple 公证。详见[安全报告](docs/releases/1.0.0-alpha.5-security.md)。

| 想做什么 | 从这里开始 |
| --- | --- |
| 将现有 egui 应用编译为 WASM，打包或发布演示 | [快速入门](crates/idea2crate-virtual-desktop/docs/quick-start.md) |
| 复用原生和网页端的界面、文件操作和多窗口 | [记事本源码](examples/notes/) · [系统设置](apps/system-settings/) |
| 在隔离页面中查找控件、输入和验证结果 | [浏览器测试接口](crates/idea2crate-virtual-desktop/) |
| 修改宿主、运行检查或报告问题 | [开发指南](docs/project.md) · [贡献指南](CONTRIBUTING.md) |

## 按项目使用技能

- [idea2crate-virtual-desktop](skills/idea2crate-virtual-desktop/SKILL.md) 指导接入、打包和测试浏览器桌面。
- [idea2crate-repo-setup](skills/idea2crate-repo-setup/SKILL.md) 只在人工明确调用时创建或更新项目规范。已有项目保留自己的 `AGENTS.md`、钩子和 CI。

例如，可以请助手「使用 $idea2crate-repo-setup 检查现有贡献规则，保留项目要求和所有检查，展示差异」。创建项目时给出目标用户、用途和首个可验证结果，说明是否仅创建本地文件。

安装时让技能安装器从 `Idea2Crate/Idea2Crate` 的已审查完整提交取出所需的 `skills/<技能名>`，放入目标仓库的 `.agents/skills/`。Codex 自带的 `skill-installer` 支持 `--repo`、`--path`、`--ref` 和 `--dest`，可直接下载归档。

每个工作区单独安装。保留随附的 `LICENSE`，更新前先检查本地修改。可在目标项目的 `.gitignore` 中加入 `/.agents/skills/idea2crate-*/`。项目自有技能仍可纳入版本管理。更新技能不会自动修改项目规则。
