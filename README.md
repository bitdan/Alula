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

## Features

### Talk to agents in the editor

- Claude Code, Codex and Antigravity share one panel (`Ctrl+Alt+I`, `⌥⌘I` on macOS).
- Choose the model, effort and permission mode; attach selected code, files and images, or paste and drop them.
- Answer commands, edits, plans and questions from the agent on cards.
- Queue the next message during an answer, or add to it right away. Each turn ends with copy and fork buttons, its duration and its usage.
- Click the speech bubble below an answer to ask a read-only follow-up in a separate panel (Claude and Codex). Closing it clears the follow-ups without changing the main chat.
- See the output of background tasks and stop them one by one (Claude and Codex).
- The status bar shows the Claude and Codex limits; when one is used up, you can choose to continue automatically after it resets.

### Preview and annotate a web page (Windows)

Start a development server in a local terminal and Ctrl-click its loopback URL. Alternatively, choose **Preview and annotate a web page** from the agent's **+** menu and enter a full URL such as `http://localhost:5173`. Requires WebView2.

Without a development server, click **Open HTML** in the preview toolbar and choose an `.html` or `.htm` file in the current local project. A temporary server on `127.0.0.1` serves the page and static assets such as stylesheets, scripts and images from the project. Refresh manually after edits. Closing the preview, switching projects or navigating to a different origin stops the server.

You can also click a project HTML file link in chat and switch between the source and **Browser** tabs. Links with line numbers still open the source at that line. Use **⋯** to expand the preview, show chat alongside it, change the viewport width or open another file.

Click **Annotate** and use the bottom toolbar to pick an element, draw with the pen, outline a rectangle or place a text note. Enable **Clip** before selecting to attach a marked screenshot of the area. Type in the comment box on the page and save to continue. Use **Notes** to review, edit or delete notes. **Add to chat** appends the notes and optional images to the original conversation draft. Review screenshots for sensitive data before sending. Reloading clears the on-page marks while keeping saved notes and screenshots in the list.

### Review changes

- See the diff of a turn or of the whole session, and keep or discard changes one by one or all at once. Files changed by commands are listed too.
- Ask about a diff without interrupting the main session (Claude and Codex), or write several comments and send them together.
- Generate commit messages with the agent you choose.

### Manage sessions

- Keep several sessions per folder. They go on running when you switch folders or close the window, in the system tray if needed.
- Search, favorite, rename, mark unread, archive and delete. Sessions waiting for you come first.
- Fork from any turn (only the last one for Antigravity), or rewind to before a prompt (Codex only).
- Continue in Claude or Codex with the conversation history or a summary.
- Use `/resume` to continue a CLI session. `claude` running in the built-in terminal connects to the window.

### Worktrees, issues and pull requests

- Start a chat in the project folder, a new worktree or an existing one. A new worktree isolates changes and can run a project setup command first.
- Start fresh in an existing worktree to keep the branch and uncommitted changes without copying messages. Archiving or deleting a chat leaves the worktree in place.
- Pick a GitHub issue, read it, write what to do, and start in a new worktree.
- Open a pull request from a session, see its checks and reviews, and hand failed checks and comments to the agent.
- Let Claude assign tasks and Codex carry them out, up to 3 at a time, each in its own worktree.

Issues and pull requests work with github.com only and need the [GitHub CLI](https://cli.github.com/) (`gh`), installed and signed in.

### Continue on your phone

Away from the computer, use your phone to read sessions, answer approvals and keep asking. The code, agents and accounts stay on the computer.

- Send messages and pictures, start chats in the project folder, a new worktree or another chat’s worktree, switch model, permissions and agent, and manage sessions.
- See plans, subagents, background tasks, changes and files; open pull requests, see checks, and remove worktrees.
- Get notified when a session needs you, fails or finishes, and tap to go straight to it.
- The phone connects directly to the computer over the local network or Tailscale, end-to-end encrypted and without a server of ours. Each device can be read-only, able to operate, or also allowed full auto. Read-only devices can view sessions and images and exchange files, but cannot approve requests, control agents or read full project files.

The Android app is released. The iOS app has the same features, but has not been tried on a real device and is not released.

### Machines without a desktop

`alula-host` is a background service without a UI. Install it on Linux and use your phone to work with the agents on that machine. See [its guide](crates/alula-hostd/README.md) (in Chinese).

### From Winc

Multiple cursors and Vim mode, syntax highlighting, language servers, external formatters, previews for Markdown, PDF, images and spreadsheets, Git diffs and the commit graph, the integrated terminal, SSH remote and WSL, plugins and themes all come from Winc; see [Winc’s README](https://github.com/DEEIX-AI/Winc/blob/dev/README.md). Alula adds an optional vertical activity bar.

Existing Winc plugins, `.winc/` project settings and `.winc-project` files keep working. Plugins from the official Winc list can be installed in **Settings › Plugins › Browse**.

## Download

Get a package from [Releases](https://github.com/bitdan/Alula/releases):

| System | Packages |
| --- | --- |
| Windows | `setup.exe`, `.msi`, or `portable.zip`, which needs no installation; x64 and arm64 |
| macOS | `.dmg` (`arm64` for Apple silicon, `x64` for Intel); not in every release, look in earlier ones |
| Linux | `.deb` or `.tar.gz`; needs glibc 2.28 or newer; x64 and arm64 |
| Linux service | `alula-host-*.tar.gz`; x64 and arm64 |
| Android | The `.apk` in the releases named “Alula Android”; needs Android 10 or newer |

The desktop packages are not code-signed, so the system blocks them the first time:

- **Windows**: in the SmartScreen prompt, choose More info → Run anyway.
- **macOS**: go to System Settings → Privacy & Security and click Open Anyway.

You can check desktop downloads against `SHA256SUMS` on the same page. The installed Windows version, macOS and Android update in the app; the portable Windows version and Linux only tell you about new versions.

## Getting started

1. Install and sign in to the agent you want to use: [Claude Code](https://claude.com/claude-code) (`claude`), [Codex](https://github.com/openai/codex) (`codex`) or [Antigravity](https://antigravity.google/) (`agy`). Accounts and costs are handled by those services.
2. The agent features are off by default. Turn them on in Settings → Modules → Agent Integration. Program paths, session archiving and commit messages are in Settings → Agent. Turn off “Prewarm Agent” there to avoid starting an agent when you open a blank chat.
3. To use your phone, turn on “Allow phones to connect” in Settings → Agent → Phone Remote, then scan the QR code with the app. Update both devices to the latest release. Both must use the [same protocol version](crates/alula-remote/protocol/README.md#版本策略).

## Status and limits

Alula is at an early stage, and is developed and used mainly on Windows 10. The macOS and Linux packages and the background service are built by CI and have not been proven in daily use.

- A worktree separates files; it is **not a security sandbox**. In full-auto mode an agent can still run commands with your permissions.
- Agents in the chat panel run on this computer; they can’t be started in SSH or WSL folders.
- Sessions can move out of Antigravity but not into it. It also has no background tasks and no questions about a diff.
- The phone can’t connect while the computer is off or asleep. Alula keeps the computer from going to sleep on its own while Phone Remote is on and a session is running.

## Alula and Winc

[Winc](https://github.com/DEEIX-AI/Winc) starts quickly, stays light, and makes editing and Git a pleasure. We also want sessions, approvals and reviews inside the editor, with a vertical activity bar to switch between them, and neither is currently planned for Winc (see [#650](https://github.com/DEEIX-AI/Winc/pull/650#issuecomment-7250618036), [#1553](https://github.com/DEEIX-AI/Winc/pull/1553#issuecomment-7610182765), [#859](https://github.com/DEEIX-AI/Winc/issues/859#issuecomment-7332263861) and [#1828](https://github.com/DEEIX-AI/Winc/issues/1828#issuecomment-7727044454)). We respect that choice, so this is a separate project that keeps merging Winc’s updates.

Alula has its own program name (`alula`), data folders and system entries, so it can be installed and run beside Winc. On the first launch it copies Winc’s settings, plugins and recent folders, leaving Winc’s own data untouched. Saved passwords and tokens are not copied.

An alula is the small group of feathers at the front edge of a bird’s wing that keeps it steady in slow flight.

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
| `crates/alula-remote` | Phone connections: pairing, encryption and the [protocol](crates/alula-remote/protocol/README.md) (in Chinese) |
| `crates/alula-hostd` | The background service without a UI |
| `crates/winc-app/src/app/agent` | The chat panel, the sessions view and worktree tasks |
| `mobile-android`, `mobile-ios` | The apps for Android and iOS, see [mobile-android](mobile-android/README.md) and [mobile-ios](mobile-ios/README.md) (in Chinese) |
| `mobile-tools` | A fake computer for testing and the Android release tools, see [mobile-tools](mobile-tools/README.md) (in Chinese) |
| `crates/winc-version/src/product.rs` | The product name, command name and links |

For the other crates, see [Winc’s README](https://github.com/DEEIX-AI/Winc/blob/dev/README.md#development).

## Feedback

- Problems with Alula and ideas about agents: [issues in this repository](https://github.com/bitdan/Alula/issues). Please don’t report them to Winc.
- Problems that also occur in the official Winc: [Winc’s issues](https://github.com/DEEIX-AI/Winc/issues). We merge the fixes.

## Thanks

Thanks to [Chenyme, DEEIX AI and everyone who contributed to Winc](https://github.com/DEEIX-AI/Winc/graphs/contributors). Without Winc and its UI toolkit, [CPUI](https://github.com/DEEIX-AI/cpui), there would be no Alula. If you like the editor, [give Winc a star](https://github.com/DEEIX-AI/Winc) or [sponsor it](https://winc.si/sponsor).

## License

Like Winc, Alula is licensed under the [GNU General Public License v3.0 or later](LICENSE). Winc is copyright Chenyme and DEEIX AI; see [NOTICE](NOTICE) for the statement of changes and third-party notices. The apps in `mobile-android` and `mobile-ios`, and `mobile-tools`, are licensed separately under [MIT](mobile-android/LICENSE).
