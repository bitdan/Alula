<p align="center">
  <img src="./crates/winc-app/assets/icon.svg" alt="Alula" width="128" />
</p>

<h1 align="center">Alula · 轻羽</h1>

<p align="center">
  快捷、流畅、灵活，让 Claude Code、Codex 和 Antigravity 直接在编辑器里干活。
</p>

<p align="center">
  <a href="./README.md">English</a> | 简体中文
</p>

<p align="center">
  <a href="https://github.com/DEEIX-AI/Winc"><img alt="基于" src="https://img.shields.io/badge/%E5%9F%BA%E4%BA%8E-DEEIX--AI%2FWinc-black" /></a>
  <a href="./LICENSE"><img alt="License" src="https://img.shields.io/badge/License-GPL--3.0--or--later-blue" /></a>
  <a href="https://github.com/DEEIX-AI/cpui"><img alt="Built with CPUI" src="https://img.shields.io/badge/Built%20with-CPUI-6e40c9" /></a>
  <img alt="Rust" src="https://img.shields.io/badge/Rust-2024-b7410e" />
</p>

> [!NOTE]
> Alula 是 [Winc](https://github.com/DEEIX-AI/Winc) 的修改版，由个人维护，与 Winc 的作者和 DEEIX AI 没有隶属关系，也未经其认可。只想要一个轻快的编辑器、不需要 Agent，请直接使用 [Winc](https://github.com/DEEIX-AI/Winc)。

## 为什么有 Alula

Winc 是一个启动快、占用低、编辑和 Git 都很顺手的编辑器，我们很喜欢它。但我们每天还要同时用几个编程 Agent，希望会话、审批和改动审查就在编辑器里完成，也希望用竖向的图标栏来切换这些视图。

Winc 的维护者已经明确，这两件事目前都不在 Winc 的计划内：

- **Agent**：Winc 专注轻量、编辑和 Git，Agent 可以在内置终端里运行，内置 Agent 会话会让它变成另一类产品（见 [#650 的说明](https://github.com/DEEIX-AI/Winc/pull/650#issuecomment-7250618036)）；以后这类功能可能由插件提供（见 [#1553](https://github.com/DEEIX-AI/Winc/pull/1553#issuecomment-7610182765)）。
- **界面布局**：有人提议加入竖向的活动栏，得到的答复是暂不计划更改外观（见 [#859](https://github.com/DEEIX-AI/Winc/issues/859#issuecomment-7332263861)）；之后提议让这些按钮的位置可以配置，也不在计划内（见 [#1828](https://github.com/DEEIX-AI/Winc/issues/1828#issuecomment-7727044454)）。

我们理解并尊重这个取舍，所以不要求上游改变方向，而是另开一个项目：

- **Alula 做什么**：在 Winc 的基础上加入 Agent 工作流，并为它调整界面。
- **Alula 不做什么**：不替代 Winc。编辑器本身的能力来自 Winc，我们会持续合并上游的更新。

Alula（小翼羽）是鸟翼前缘的一小簇羽毛，让鸟在低速时也能飞得稳。

## 比 Winc 多了什么

Agent 功能默认关闭，在「设置 → 模块 → Agent 接入」中打开。会话归档、程序路径和提交信息生成可在「设置 → Agent」中配置。需要先安装并登录要用的 Agent 的命令行程序：[Claude Code](https://claude.com/claude-code)（`claude`）、[Codex](https://github.com/openai/codex)（`codex`）或 [Antigravity](https://antigravity.google/)（`agy`）；账号和费用由各自的服务管理。

| 方面 | 能力 |
| --- | --- |
| 聊天面板 | 在编辑器右侧与 Claude、Codex 或 Antigravity 对话（`Ctrl+Alt+I`，macOS 为 `⌥⌘I`），可选模型、思考强度和权限模式，带上选中的代码、文件和图片 |
| 审批与审查 | 在面板里允许或拒绝命令和改动；查看每个文件的差异，逐个或全部保留、丢弃 |
| 多会话 | 同一目录可以有多段会话；换目录或新开会话后，原来的接着跑 |
| 会话视图 | 按项目或标题搜索，支持分叉任一 Agent 的会话、收藏、标记未读、归档和删除。在面板里按 `Ctrl+F` 搜索当前对话。等你处理的会话排在最上面。默认闲置 7 天后自动归档。输入 `/resume` 可接入命令行会话 |
| 工作树任务 | 让 Agent 在独立的 Git 工作树和分支里改，主目录不受影响；可与基准分支比较，也可以先运行项目的准备命令 |
| 换 Agent 继续 | 把一段会话从 Claude 转给 Codex，或反过来；Antigravity 的会话可以换到 Claude 或 Codex 继续，对话历史一起带过去（思考过程除外）；暂不支持换到 Antigravity |
| 用量与额度 | 显示每一轮的输入、输出 token；状态栏显示 Claude 和 Codex 的额度，用完后可以选择在重置后自动继续 |
| 终端接入 | 在内置终端里运行的 `claude` 会连上当前窗口：能看到选区，提出的修改以差异打开 |
| 图标栏 | 可选的竖向图标栏，切换文件、搜索、提交、Agent 和终端 |

工作树只隔离文件，**不是安全沙箱**：在全自动模式下，Agent 仍能以你的权限运行命令。

## 来自 Winc 的能力

多光标编辑和 Vim 模式、语法高亮、语言服务器、外部格式化工具、Markdown / PDF / 图片 / 表格预览、Git 差异与提交图、内置终端、SSH 远程和 WSL、插件与主题，这些都来自 Winc。完整说明和性能数据见 [Winc 的 README](https://github.com/DEEIX-AI/Winc/blob/dev/README.zh-CN.md)。

现有的 Winc 插件、项目里的 `.winc/` 配置和 `.winc-project` 文件可以继续使用。官方 Winc 列表里的插件可以在「设置 › 插件 › 浏览」中安装。

## 下载安装

在 [Releases](https://github.com/bitdan/Alula/releases) 下载，各平台都有 x64 和 arm64 版本：

| 系统 | 安装包 |
| --- | --- |
| Windows | `setup.exe`、`.msi`，或免安装的 `portable.zip` |
| macOS | `.dmg`（Apple 芯片选 `arm64`，Intel 选 `x64`）；不是每个版本都有，没有时到以前的版本里找 |
| Linux | `.deb` 或 `.tar.gz`，需要 glibc 2.28 或更新版本 |

安装包没有代码签名，首次打开时系统会拦截：

- **Windows**：在 SmartScreen 提示里选「更多信息 → 仍要运行」。
- **macOS**：到「系统设置 → 隐私与安全性」里点「仍要打开」。

下载后可以用同一页的 `SHA256SUMS` 核对文件。

## 现状

Alula 还在早期：

- 主要在 Windows 10 上开发和使用；macOS 和 Linux 的安装包由 CI 构建，还没有经过日常使用的验证。
- 没有应用内更新，新版本需要到 [Releases](https://github.com/bitdan/Alula/releases) 下载。
- SSH 远程在 `0.3.601-1` 中不能用；之后的版本会在连接时从 Releases 自动下载所需的服务程序，这个功能还没有充分验证。

## 从源代码构建

需要 Rust，`rust-toolchain.toml` 会自动选用对应的工具链。Windows（PowerShell 7）：

```powershell
cargo build --release -p winc -p winc-pty
./release/windows/conpty.ps1 -Destination target/release
./target/release/alula.exe
```

macOS 和 Linux：

```bash
cargo build --release -p winc -p winc-pty
./target/release/alula
```

`winc-pty` 是内置终端的辅助程序，要与 `alula` 放在同一目录。

## 与 Winc 同时安装

Alula 有自己的程序名（`alula`）、数据目录和系统登记，可以与 Winc 同时安装、同时运行。第一次启动时，会把 Winc 的设置、插件和最近打开的目录复制一份过来，不改动 Winc 的数据；保存过的密码和令牌不会带过来。

## 命令行

```bash
alula .                  # 打开当前目录
alula file.rs:12:5       # 打开文件并跳到指定的行和列
alula --wait file        # 等标签页关闭后再退出，例如作为 Git 的编辑器
cargo build 2>&1 | alula -   # 读取标准输入
```

运行 `alula --help` 查看全部选项。

## 开发

```bash
cargo test --workspace --no-fail-fast
cargo clippy --workspace --all-targets -- -D warnings
```

来自上游的 crate 沿用 `winc-*` 的名字，便于合并上游；`alula-*` 是 Alula 自己的。Alula 自己的部分主要在：

| 位置 | 内容 |
| --- | --- |
| `crates/alula-agent` | 与 Claude Code、Codex、Antigravity 通信，会话转换 |
| `crates/alula-host` | Agent 的核心：会话、审批、记录和工作树任务，不含界面 |
| `crates/winc-app/src/app/agent` | 聊天面板、会话视图、工作树任务 |
| `mobile-android`、`mobile-ios` | 安卓和 iOS 上的 App，见 [mobile-android](mobile-android/README.md) 和 [mobile-ios](mobile-ios/README.md) |
| `crates/winc-version/src/product.rs` | 产品名、命令名和各链接 |

其余 crate 的职责见 [Winc 的 README](https://github.com/DEEIX-AI/Winc/blob/dev/README.zh-CN.md#开发)。

## 反馈

- Alula 的问题、Agent 相关的建议：提到[本仓库的 Issues](https://github.com/bitdan/Alula/issues)，请不要提给 Winc。
- 在官方 Winc 上也能复现的问题：提到 [Winc 的 Issues](https://github.com/DEEIX-AI/Winc/issues)，修复后我们会合并过来。

## 致谢

感谢 [Chenyme、DEEIX AI 和 Winc 的所有贡献者](https://github.com/DEEIX-AI/Winc/graphs/contributors)。没有 Winc 和界面库 [CPUI](https://github.com/DEEIX-AI/cpui)，就没有 Alula。喜欢这个编辑器的话，欢迎去[给 Winc 点个 Star](https://github.com/DEEIX-AI/Winc)，或[赞助 Winc](https://winc.si/zh-cn/sponsor)。

## 许可证

Alula 与 Winc 一样，以 [GNU General Public License v3.0 or later](LICENSE) 授权。Winc 的版权归 Chenyme 和 DEEIX AI 所有，修改说明和第三方声明见 [NOTICE](NOTICE)。`mobile-android`、`mobile-ios` 里的 App 和 `mobile-tools` 单独以 [MIT](mobile-android/LICENSE) 授权。
