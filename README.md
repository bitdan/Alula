<p align="center">
  <img src="./crates/winc-app/assets/icon.svg" alt="Alula" width="128" />
</p>

<h1 align="center">Alula</h1>

<p align="center">
  Fast. Fluid. Flexible. An editor where Claude Code, Codex and Antigravity work beside you.
</p>

<p align="center">
  English | <a href="./README.zh-CN.md">简体中文</a>
</p>

<p align="center">
  <a href="https://github.com/DEEIX-AI/Winc"><img alt="Based on" src="https://img.shields.io/badge/Based%20on-DEEIX--AI%2FWinc-black" /></a>
  <a href="./LICENSE"><img alt="License" src="https://img.shields.io/badge/License-GPL--3.0--or--later-blue" /></a>
  <a href="https://github.com/DEEIX-AI/cpui"><img alt="Built with CPUI" src="https://img.shields.io/badge/Built%20with-CPUI-6e40c9" /></a>
  <img alt="Rust" src="https://img.shields.io/badge/Rust-2024-b7410e" />
</p>

> [!NOTE]
> Alula is a modified version of [Winc](https://github.com/DEEIX-AI/Winc), maintained by an individual. It is not affiliated with or endorsed by the authors of Winc or DEEIX AI. If you want a light, fast editor and don’t need agents, use [Winc](https://github.com/DEEIX-AI/Winc) itself.

## Why Alula exists

Winc starts quickly, stays light, and makes editing and Git a pleasure. We like it a lot. We also work with several coding agents every day, and want their sessions, approvals and changes to live inside the editor, with a vertical activity bar to switch between these views.

The maintainers of Winc have made it clear that neither is currently planned for Winc:

- **Agents**: Winc focuses on being light, on editing and on Git, agents can already run in its terminal, and built-in agent sessions would turn it into a different kind of product (see [their explanation in #650](https://github.com/DEEIX-AI/Winc/pull/650#issuecomment-7250618036), in Chinese). Plugins may offer something similar later (see [#1553](https://github.com/DEEIX-AI/Winc/pull/1553#issuecomment-7610182765)).
- **Layout**: a request for a vertical activity bar was answered with no current plans to change the appearance (see [#859](https://github.com/DEEIX-AI/Winc/issues/859#issuecomment-7332263861)), and a later one to make the position of those buttons configurable is not planned either (see [#1828](https://github.com/DEEIX-AI/Winc/issues/1828#issuecomment-7727044454)).

We understand and respect that choice, so this is a separate project rather than a request for Winc to change:

- **What Alula does**: adds an agent workflow on top of Winc, and adapts the interface to it.
- **What Alula doesn’t do**: replace Winc. The editor itself comes from Winc, and we keep merging its updates.

An alula is the small group of feathers at the front edge of a bird’s wing that keeps it steady in slow flight.

## What Alula adds

The agent features are off by default. Turn them on in Settings → Modules → Agent Integration. Settings → Agent lets you configure session archiving, program paths and commit message generation. You need the command-line program of the agent you want to use, installed and signed in: [Claude Code](https://claude.com/claude-code) (`claude`), [Codex](https://github.com/openai/codex) (`codex`) or [Antigravity](https://antigravity.google/) (`agy`); accounts and costs are handled by those services.

| Area | Capabilities |
| --- | --- |
| Chat panel | Talk to Claude, Codex or Antigravity beside the editor (`Ctrl+Alt+I`, `⌥⌘I` on macOS); choose the model, effort and permission mode, and attach selected code, files and images |
| Approval and review | Allow or deny commands and edits in the panel; open the diff of each file, and keep or discard changes one by one or all at once |
| Several sessions | Keep more than one session per folder; they go on running when you switch folders or start another |
| Sessions view | Search by project or title, fork sessions of any agent, add them to favorites, mark them unread, archive them, or delete them. Press `Ctrl+F` in the panel to find text in a conversation. Sessions waiting for you come first. Idle sessions are archived after 7 days by default. Use `/resume` to continue a CLI session |
| Worktree tasks | Let an agent work in its own Git worktree and branch, leaving your main folder alone; compare with the base branch, and run a project setup command first |
| Switch agents | Hand a session from Claude to Codex or back, or continue an Antigravity session in Claude or Codex, with its conversation history (except the thinking); continuing in Antigravity is not available yet |
| Usage and limits | See the input and output tokens of each turn, and the Claude and Codex limits in the status bar; when a limit is used up, you can choose to continue automatically after it resets |
| Terminal link | `claude` running in the built-in terminal connects to the window: it sees your selection, and its edits open as diffs |
| Activity bar | An optional vertical bar for files, search, commit, the agent and the terminal |

A worktree separates files; it is **not a security sandbox**. In full-auto mode an agent can still run commands with your permissions.

## What comes from Winc

Multiple cursors and Vim mode, syntax highlighting, language servers, external formatters, previews for Markdown, PDF, images and spreadsheets, Git diffs and the commit graph, the integrated terminal, SSH remote and WSL, plugins and themes all come from Winc. See [Winc’s README](https://github.com/DEEIX-AI/Winc/blob/dev/README.md) for the full description and performance figures.

Existing Winc plugins, `.winc/` project settings and `.winc-project` files keep working. Plugins from the official Winc list can be installed in **Settings › Plugins › Browse**.

## Download

Get a package from [Releases](https://github.com/bitdan/Alula/releases). Every platform has x64 and arm64 versions:

| System | Packages |
| --- | --- |
| Windows | `setup.exe`, `.msi`, or `portable.zip`, which needs no installation |
| macOS | `.dmg` (`arm64` for Apple silicon, `x64` for Intel); not in every release, look in earlier ones |
| Linux | `.deb` or `.tar.gz`; needs glibc 2.28 or newer |

The packages are not code-signed, so the system blocks them the first time:

- **Windows**: in the SmartScreen prompt, choose More info → Run anyway.
- **macOS**: go to System Settings → Privacy & Security and click Open Anyway.

You can check your download against `SHA256SUMS` on the same page.

## Status

Alula is at an early stage:

- It is developed and used mainly on Windows 10. The macOS and Linux packages are built by CI and have not been proven in daily use.
- There are no in-app updates; get new versions from [Releases](https://github.com/bitdan/Alula/releases).
- SSH remote does not work in `0.3.601-1`. Later versions download the server program it needs from Releases when connecting; this has not been tested much yet.

## Build from source

You need Rust; `rust-toolchain.toml` selects the toolchain. On Windows (PowerShell 7):

```powershell
cargo build --release -p winc -p winc-pty
./release/windows/conpty.ps1 -Destination target/release
./target/release/alula.exe
```

On macOS and Linux:

```bash
cargo build --release -p winc -p winc-pty
./target/release/alula
```

`winc-pty` is the helper of the built-in terminal and must sit in the same folder as `alula`.

## Side by side with Winc

Alula has its own program name (`alula`), data folders and system entries, so it can be installed and run beside Winc. On the first launch it copies Winc’s settings, plugins and recent folders, leaving Winc’s own data untouched. Saved passwords and tokens are not copied.

## Command line

```bash
alula .                  # open the current folder
alula file.rs:12:5       # open a file at a line and column
alula --wait file        # exit when the tab is closed, for example as Git's editor
cargo build 2>&1 | alula -   # read standard input
```

Run `alula --help` for all options.

## Development

```bash
cargo test --workspace --no-fail-fast
cargo clippy --workspace --all-targets -- -D warnings
```

The crates from upstream keep their `winc-*` names to make merging easier; `alula-*` crates are Alula’s own. Alula’s own code is mainly in:

| Location | Contents |
| --- | --- |
| `crates/alula-agent` | Communication with Claude Code, Codex and Antigravity, and converting sessions between them |
| `crates/alula-host` | The agent core: sessions, approvals, records and worktree tasks, without any UI |
| `crates/winc-app/src/app/agent` | The chat panel, the sessions view and worktree tasks |
| `mobile-android`, `mobile-ios` | The apps for Android and iOS, see [mobile-android](mobile-android/README.md) and [mobile-ios](mobile-ios/README.md) (in Chinese) |
| `crates/winc-version/src/product.rs` | The product name, command name and links |

For the other crates, see [Winc’s README](https://github.com/DEEIX-AI/Winc/blob/dev/README.md#development).

## Feedback

- Problems with Alula and ideas about agents: [issues in this repository](https://github.com/bitdan/Alula/issues). Please don’t report them to Winc.
- Problems that also occur in the official Winc: [Winc’s issues](https://github.com/DEEIX-AI/Winc/issues). We merge the fixes.

## Thanks

Thanks to [Chenyme, DEEIX AI and everyone who contributed to Winc](https://github.com/DEEIX-AI/Winc/graphs/contributors). Without Winc and its UI toolkit, [CPUI](https://github.com/DEEIX-AI/cpui), there would be no Alula. If you like the editor, [give Winc a star](https://github.com/DEEIX-AI/Winc) or [sponsor it](https://winc.si/sponsor).

## License

Like Winc, Alula is licensed under the [GNU General Public License v3.0 or later](LICENSE). Winc is copyright Chenyme and DEEIX AI; see [NOTICE](NOTICE) for the statement of changes and third-party notices. The apps in `mobile-android` and `mobile-ios`, and `mobile-tools`, are licensed separately under [MIT](mobile-android/LICENSE).
