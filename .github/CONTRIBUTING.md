# 参与贡献 / Contributing

## 中文

- **先看该提给谁**：Agent、图标栏等 Alula 特有的部分提到本仓库；编辑器的通用改进，建议先提给 [Winc](https://github.com/DEEIX-AI/Winc)，合并后我们会同步过来。
- **较大的改动先开 Issue 商量**，小修复可以直接提交 PR。
- **目标分支**是 `main`，一个 PR 只做一件事。
- **便于合并上游**：新功能尽量写在新文件里，少动上游已有的代码，来自上游的 crate 保留 `winc-*` 的名字，自己新建的用 `alula-*`。
- **提交信息**用英文的 `type: subject`，例如 `fix: keep the cursor column after undo`。
- 界面文字要同时加到 `zh-CN` 和 `en-US`。
- 提交前运行 PR 模板里的三条检查命令。

提交的代码按 [GPL-3.0-or-later](../LICENSE) 授权，不需要另外签协议。构建方法见 [README](../README.zh-CN.md#从源代码构建)。

## English

- **Where to send it**: agents, the activity bar and other parts specific to Alula belong here. Please offer general editor improvements to [Winc](https://github.com/DEEIX-AI/Winc) first; we merge them from there.
- **Open an issue before a large change.** Small fixes can go straight to a pull request.
- **Target `main`**, with one change per pull request.
- **Keep merging from Winc easy**: put new features in new files, change existing code as little as possible, keep the `winc-*` names of upstream crates, and name our own `alula-*`.
- **Commit messages** use `type: subject`, for example `fix: keep the cursor column after undo`.
- Add interface text to `zh-CN` and `en-US`.
- Run the three checks in the pull request template first.

Contributions are licensed under [GPL-3.0-or-later](../LICENSE); there is no separate agreement to sign. See the [README](../README.md#build-from-source) for how to build.
