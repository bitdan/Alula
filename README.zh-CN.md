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

## 功能

### 在编辑器里和 Agent 对话

- 支持 Claude Code、Codex 和 Antigravity，用同一个面板（`Ctrl+Alt+I`，macOS 为 `⌥⌘I`）。
- 可选模型、思考强度和权限模式，带上选中的代码、文件和图片，也可以粘贴和拖入。
- 命令、改动、计划和 Agent 的提问都在卡片上答复。
- 回答途中可以排队下一条，或马上追加；每轮末尾能复制、分叉，显示用时和用量。
- 点回答下方的气泡，在独立面板中只读追问（Claude、Codex）。关闭后清除临时问答，不影响主会话。
- 后台任务能看输出、单独停止（Claude、Codex）。
- 状态栏显示 Claude 和 Codex 的额度，用完后可以选择在重置后自动继续。

### 网页预览与标注（Windows）

在本地终端启动开发服务器，按住 Ctrl 点击回环地址，或在 Agent 的「＋」菜单选择「网页预览与标注」，输入完整地址（如 `http://localhost:5173`）。需要 WebView2 运行时。

没有开发服务器时，在预览工具栏点击「打开 HTML」，选择当前本地项目中的 `.html` 或 `.htm` 文件。预览通过 `127.0.0.1` 上的临时服务加载页面和项目内的样式、脚本、图片等静态资源。修改文件后手动刷新。关闭预览、切换项目或前往其他来源时，临时服务会停止。

也可以直接点击聊天中的项目 HTML 文件链接，在源码和「浏览器」标签之间切换。带行号的链接仍定位到源码。在「⋯」里可以切换并排聊天与放大预览、设置页面宽度或打开其他文件。

点击「标注」，在底部工具栏选择点选、画笔、框选或文字。选取前勾选「附选区图」可将带标记的局部截图附在意见里。在页面上的意见框中输入要求，保存后可继续标注。用「意见」查看、修改或删除已有意见。点击「加入对话」会将意见和可选截图追加到打开预览时的会话草稿，检查截图中的敏感信息后再发送。刷新页面会清除页面上的标记，已保存的意见和截图仍在意见列表里。

### 审查改动

- 查看本轮或整段会话的差异，逐个或全部保留、丢弃；用命令改的文件也列出来。
- 对着差异追问，不打断主会话（Claude、Codex）；写下多处意见，一次发给 Agent。
- 用选定的 Agent 生成提交信息。

### 管理会话

- 同一目录可以有多段会话，换目录、关窗口后接着跑；需要时留在系统托盘。
- 搜索、收藏、重命名、标记未读、归档和删除；等你处理的排在最上面。
- 从任意一轮分叉（Antigravity 只能从最后一轮），或回退到某条提问之前（只有 Codex）。
- 带着对话历史或一份摘要，换到 Claude 或 Codex 继续。
- 输入 `/resume` 接入命令行里的会话；内置终端里运行的 `claude` 会连上当前窗口。

### 工作树、Issue 和 PR

- 新建对话时，选项目目录、新工作树或已有工作树。新工作树会隔离改动，可以先运行项目的准备命令。
- 在已有工作树里新开对话，沿用分支和未提交的改动，不带入原对话的消息。归档或删除对话不会移除工作树。
- 选一个 GitHub Issue，看过内容、写好要求，在新工作树里开始。
- 从会话开 PR，看检查结果和评审意见，把失败的检查和意见交给 Agent。
- 让 Claude 分派任务、Codex 执行，最多 3 个并行，各在自己的工作树里。

Issue 和 PR 只支持 github.com，要装好并登录 [GitHub CLI](https://cli.github.com/)（`gh`）。

### 在手机上继续

离开电脑时，用手机看会话、答审批、继续提问；代码、Agent 和账号都留在电脑上。

- 发消息和图片，新建对话时选择项目目录、新工作树或已有对话的工作树，换模型、权限和 Agent，管理会话。
- 看计划、子代理、后台任务、改动和文件；开 PR、看检查结果、移除工作树。
- 等你处理、出错或答完时提醒，点开直达那段会话。
- 通过局域网或 Tailscale 直接连电脑，内容端到端加密，不经过我们的服务器。每台设备可以设成只读、可操作，或允许全自动。只读设备可以查看会话和图片、与电脑互传，不能答审批、控制 Agent 或读取项目中的完整文件。

安卓版已发布。iOS 版功能相同，还没有在真机上试过，也没有发布。

### 没有桌面的机器

`alula-host` 是没有界面的后台服务，装在 Linux 上，用手机操作那台机器上的 Agent。安装方法见[它的说明](crates/alula-hostd/README.md)。

### 来自 Winc 的能力

多光标和 Vim 模式、语法高亮、语言服务器、外部格式化工具、Markdown / PDF / 图片 / 表格预览、Git 差异与提交图、内置终端、SSH 远程和 WSL、插件与主题，都来自 Winc，见 [Winc 的 README](https://github.com/DEEIX-AI/Winc/blob/dev/README.zh-CN.md)。Alula 另外加了可选的竖向图标栏。

现有的 Winc 插件、项目里的 `.winc/` 配置和 `.winc-project` 文件可以继续使用。官方 Winc 列表里的插件可以在「设置 › 插件 › 浏览」中安装。

## 下载安装

在 [Releases](https://github.com/bitdan/Alula/releases) 下载：

| 系统 | 安装包 |
| --- | --- |
| Windows | `setup.exe`、`.msi`，或免安装的 `portable.zip`；x64 和 arm64 |
| macOS | `.dmg`（Apple 芯片选 `arm64`，Intel 选 `x64`）；不是每个版本都有，没有时到以前的版本里找 |
| Linux | `.deb` 或 `.tar.gz`，需要 glibc 2.28 或更新版本；x64 和 arm64 |
| Linux 后台服务 | `alula-host-*.tar.gz`；x64 和 arm64 |
| 安卓 | 名为「Alula Android」的版本里的 `.apk`，需要 Android 10 或更新版本 |

桌面安装包没有代码签名，首次打开时系统会拦截：

- **Windows**：在 SmartScreen 提示里选「更多信息 → 仍要运行」。
- **macOS**：到「系统设置 → 隐私与安全性」里点「仍要打开」。

桌面版可以用同一页的 `SHA256SUMS` 核对文件。Windows 安装版、macOS 版和安卓版在应用内更新；Windows 便携版和 Linux 版只提醒，要自己下载。

## 开始使用

1. 安装并登录要用的 Agent：[Claude Code](https://claude.com/claude-code)（`claude`）、[Codex](https://github.com/openai/codex)（`codex`）或 [Antigravity](https://antigravity.google/)（`agy`）。账号和费用由各自的服务管理。
2. Agent 功能默认关闭，在「设置 → 模块 → Agent 接入」中打开。程序路径、会话归档和提交信息在「设置 → Agent」中配置。在这里关闭「预热 Agent」，打开空白会话时就不会提前启动 Agent。
3. 要用手机时，在「设置 → Agent → 手机远程」打开「允许手机连接」，再用 App 扫描二维码。请将电脑和手机都更新到最新版。两端必须使用[相同的协议版本](crates/alula-remote/protocol/README.md#版本策略)。

## 现状和限制

Alula 还在早期，主要在 Windows 10 上开发和使用。macOS 和 Linux 的安装包、后台服务由 CI 构建，还没有经过日常使用的验证。

- 工作树只隔离文件，**不是安全沙箱**：在全自动模式下，Agent 仍能以你的权限运行命令。
- 聊天面板里的 Agent 在本机运行，不能在 SSH 或 WSL 的目录里启动。
- 会话可以从 Antigravity 换出，不能换进；它也没有后台任务和差异追问。
- 电脑关机或休眠时，手机连不上；开着手机远程、有会话在跑时，Alula 会阻止电脑自动休眠。

## 和 Winc 的关系

[Winc](https://github.com/DEEIX-AI/Winc) 启动快、占用低，编辑和 Git 都很顺手。我们还希望会话、审批和改动审查就在编辑器里完成，并用竖向的图标栏切换视图，而这两件事目前都不在 Winc 的计划内（见 [#650](https://github.com/DEEIX-AI/Winc/pull/650#issuecomment-7250618036)、[#1553](https://github.com/DEEIX-AI/Winc/pull/1553#issuecomment-7610182765)、[#859](https://github.com/DEEIX-AI/Winc/issues/859#issuecomment-7332263861)、[#1828](https://github.com/DEEIX-AI/Winc/issues/1828#issuecomment-7727044454)）。我们尊重这个取舍，所以另开一个项目，并持续合并上游的更新。

Alula 有自己的程序名（`alula`）、数据目录和系统登记，可以与 Winc 同时安装、同时运行。第一次启动时，会把 Winc 的设置、插件和最近打开的目录复制一份过来，不改动 Winc 的数据；保存过的密码和令牌不会带过来。

Alula（小翼羽）是鸟翼前缘的一小簇羽毛，让鸟在低速时也能飞得稳。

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
| `crates/alula-remote` | 手机连接：配对、加密和[通信约定](crates/alula-remote/protocol/README.md) |
| `crates/alula-hostd` | 没有界面的后台服务 |
| `crates/winc-app/src/app/agent` | 聊天面板、会话视图、工作树任务 |
| `mobile-android`、`mobile-ios` | 安卓和 iOS 上的 App，见 [mobile-android](mobile-android/README.md) 和 [mobile-ios](mobile-ios/README.md) |
| `mobile-tools` | 假电脑和安卓的发布工具，见 [mobile-tools](mobile-tools/README.md) |
| `crates/winc-version/src/product.rs` | 产品名、命令名和各链接 |

其余 crate 的职责见 [Winc 的 README](https://github.com/DEEIX-AI/Winc/blob/dev/README.zh-CN.md#开发)。

## 反馈

- Alula 的问题、Agent 相关的建议：提到[本仓库的 Issues](https://github.com/bitdan/Alula/issues)，请不要提给 Winc。
- 在官方 Winc 上也能复现的问题：提到 [Winc 的 Issues](https://github.com/DEEIX-AI/Winc/issues)，修复后我们会合并过来。

## 致谢

感谢 [Chenyme、DEEIX AI 和 Winc 的所有贡献者](https://github.com/DEEIX-AI/Winc/graphs/contributors)。没有 Winc 和界面库 [CPUI](https://github.com/DEEIX-AI/cpui)，就没有 Alula。喜欢这个编辑器的话，欢迎去[给 Winc 点个 Star](https://github.com/DEEIX-AI/Winc)，或[赞助 Winc](https://winc.si/zh-cn/sponsor)。

## 许可证

Alula 与 Winc 一样，以 [GNU General Public License v3.0 or later](LICENSE) 授权。Winc 的版权归 Chenyme 和 DEEIX AI 所有，修改说明和第三方声明见 [NOTICE](NOTICE)。`mobile-android`、`mobile-ios` 里的 App 和 `mobile-tools` 单独以 [MIT](mobile-android/LICENSE) 授权。
