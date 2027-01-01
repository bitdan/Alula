//! 和 Agent 的对话：Claude Code、Codex 和 Antigravity 用同一套会话（协议见 `alula_agent::chat`）。
//!
//! 这里是会话的状态和规则，不知道界面长什么样：排队、审批、计划、改动、记录，和换 Agent、分叉、
//! 指挥执行者。续上沿用原编号，分叉另取编号，见 `fork`。

pub mod acp;
pub mod activity;
mod automatic;
pub mod background;
pub mod brief;
pub mod context;
pub mod draft;
pub mod fault;
pub mod flow;
pub mod footer;
pub mod fork;
pub mod handoff;
pub mod handoff_file;
pub mod lead;
mod models;
pub use models::cached as cached_models;
pub mod no_plan;
pub mod options;
pub mod pass;
pub(crate) mod phone;
pub mod pictures;
pub mod plan;
pub mod question;
pub mod records;
pub mod remote;
pub mod resume;
pub mod rewind;
pub mod saved;
mod session;
pub mod status;
mod steer;
pub mod summary;
pub mod switch;
pub mod tools;
pub mod unasked;
pub mod wording;

pub use background::{BackgroundState, BackgroundTask, BackgroundTasks};
pub use draft::Attachment;
pub use footer::{tokens_text, took_text};
pub use options::{MenuItem, mode_label};
pub use pictures::{Picture, PictureState};
pub(crate) use plan::limit_window;
pub use plan::resets_text;
pub use question::Asking;
pub use resume::limit_row_text;
pub use saved::now as saved_now;
pub(crate) use saved::saved_name;
pub use saved::{Record, forget, raised, remember, take_back};
#[cfg(any(test, feature = "test-support"))]
pub use saved::{load_saved, use_file_for_test};
pub(crate) use session::clean_name;
pub use session::{Effect, Restore, Session};
pub(crate) use status::AgentRun;
pub use status::{Strip, ago};
pub use tools::Tool;

use alula_agent::chat::ApprovalKind;
use winc_i18n::t;

/// 随提问带上的选中代码最多这么多字符。
pub const CONTEXT_LIMIT: usize = 20_000;

/// 命令行最多显示这么多字符。
const COMMAND_LIMIT: usize = 160;

/// 对话里的一段。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// 哪一种。
    pub kind: EntryKind,
    /// 文字。Agent 的回答里可以有 ```` ``` ```` 围起来的代码。
    pub text: String,
    /// 改过几次：绘制时据此判断折好的行还能不能用。
    pub revision: u64,
    /// 工具块（`kind` 为 [`EntryKind::Tool`] 时）。
    pub tool: Option<Box<tools::Tool>>,
    /// 这一轮用的时间：记在一轮的最后一段回答上，下面画一行「用时 · 复制」。
    pub took: Option<std::time::Duration>,
    /// 这一轮用掉的 token，和 `took` 记在同一段上。
    pub tokens: Option<alula_agent::chat::TurnUsage>,
    /// 一轮的最后一段回答：它是怎么结束的，下面画一行「复制 · 分叉 · 用时」。用时在 `took`。
    pub end: Option<Box<alula_agent::chat::TurnEnd>>,
    /// 这个提问开始的那一轮的编号，见 `rewind`；途中追加的、Agent 没给编号的没有。
    pub turn: Option<String>,
    /// 从这一段起连着的几个工具块折成的一行点开了，见 `fold`。
    pub unfolded: bool,
    /// 手机上发来的提问：手机给的编号，它据此认出自己发的，见 `crate::phone`。
    pub sent: Option<String>,
    /// 提问带的图片，见 [`pictures`]。
    pub images: Vec<Picture>,
}

/// 对话里一段的种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    /// 用户的提问。
    User,
    /// Agent 的回答。
    Agent,
    /// Codex 的实施计划，正文与进度条分开显示。
    Proposal,
    /// 过程：运行的命令、用的工具、审批的结果。
    Note,
    /// 工具块，见 [`tools::Tool`]。
    Tool,
    /// 出错。
    Error,
}

/// 审批要做的事最要紧的一行：命令本身、改哪些文件；别的种类为 `None`，照 [`approval_text`] 说。
pub(crate) fn approval_line(what: &ApprovalKind) -> Option<String> {
    match what {
        ApprovalKind::Command { command, .. } => Some(short_command(command)),
        ApprovalKind::Files { changes, .. } => {
            let names: Vec<&str> = changes.iter().map(|c| c.path.as_str()).collect();
            Some(names.join("、"))
        }
        ApprovalKind::Delegation { title, .. } => Some(title.clone()),
        _ => None,
    }
}

/// 审批要做的事的全文，和上面一句说明，画在「总览」里：允许以前要看得到全部内容。
pub fn approval_card(what: &ApprovalKind) -> (&'static str, String) {
    match what {
        ApprovalKind::Command { command, .. } => {
            let command = bare_command(command).trim().to_owned();
            (t!("agent-overview-ask-command"), command)
        }
        ApprovalKind::Files { changes, .. } => {
            let names: Vec<&str> = changes.iter().map(|c| c.path.as_str()).collect();
            (t!("agent-overview-ask-files"), names.join("\n"))
        }
        ApprovalKind::Permissions { .. } => {
            (t!("agent-overview-ask-permissions"), approval_text(what))
        }
        ApprovalKind::Tool { .. } => (t!("agent-overview-ask-tool"), approval_text(what)),
        ApprovalKind::Delegation { title, .. } => {
            (t!("agent-overview-ask-delegation"), title.clone())
        }
        ApprovalKind::Setup { command, .. } => (t!("agent-overview-ask-setup"), command.clone()),
        ApprovalKind::Plan => (t!("agent-overview-ask-plan"), String::new()),
    }
}

/// 审批要做的事，一句话。
pub fn approval_text(what: &ApprovalKind) -> String {
    match what {
        ApprovalKind::Permissions { permissions, .. } => {
            use alula_agent::chat::Permission;
            let details: Vec<String> = permissions
                .iter()
                .map(|permission| match permission {
                    Permission::Network => t!("agent-chat-permission-network").to_owned(),
                    Permission::Read(path) => {
                        t!("agent-chat-permission-read", path = path.as_str())
                    }
                    Permission::Write(path) => {
                        t!("agent-chat-permission-write", path = path.as_str())
                    }
                })
                .collect();
            t!(
                "agent-chat-ask-permissions",
                permissions = details.join("\n")
            )
        }
        ApprovalKind::Command { command, .. } => {
            t!("agent-chat-ask-command", command = short_command(command))
        }
        ApprovalKind::Files { changes, .. } => {
            let names: Vec<&str> = changes.iter().map(|c| c.path.as_str()).collect();
            t!(
                "agent-chat-ask-files",
                count = changes.len(),
                names = names.join("、")
            )
        }
        ApprovalKind::Tool { name, detail } => {
            let tool = format!("{name} {detail}");
            let tool = wording::tool_title(&tool).unwrap_or(tool);
            t!("agent-chat-ask-tool", tool = tool.trim_end())
        }
        ApprovalKind::Delegation {
            title,
            text,
            folder,
            mode,
            ..
        } => t!(
            "agent-lead-ask",
            title = title.as_str(),
            text = text.as_str(),
            folder = folder.as_str(),
            mode = mode.as_str()
        ),
        ApprovalKind::Setup {
            command,
            folder,
            repo,
            env,
        } => {
            // 同意的是整份内容，一样都不能少。
            let mut lines = vec![
                t!("agent-task-setup-confirm").to_owned(),
                t!("terminal-run-confirm-command", command = command.as_str()),
                t!("terminal-run-confirm-cwd", cwd = folder.as_str()),
            ];
            lines.extend(env.iter().map(|(key, value)| {
                let variable = format!("{key}={value}");
                t!("terminal-run-confirm-env", variable = variable)
            }));
            lines.push(t!("agent-task-setup-repo", repo = repo.as_str()));
            lines.join("\n")
        }
        ApprovalKind::Plan => t!("agent-chat-ask-plan").to_owned(),
    }
}

/// 去掉 Agent 套在命令外面的 shell（`"…\\pwsh.exe" -Command "…"`、`bash -lc '…'`），只留真正要跑的命令。
fn bare_command(command: &str) -> &str {
    [" -Command ", " -lc ", " -c "]
        .iter()
        .find_map(|flag| command.split_once(flag).map(|(_, rest)| rest))
        .map_or(command, |rest| {
            let rest = rest.trim();
            let quoted = rest.len() >= 2
                && (rest.starts_with('"') && rest.ends_with('"')
                    || rest.starts_with('\'') && rest.ends_with('\''));
            if quoted {
                &rest[1..rest.len() - 1]
            } else {
                rest
            }
        })
}

/// [`bare_command`] 截短，换行换成空格。
pub(crate) fn short_command(command: &str) -> String {
    let flat = (bare_command(command).split_whitespace())
        .collect::<Vec<_>>()
        .join(" ");
    match flat.char_indices().nth(COMMAND_LIMIT) {
        Some((cut, _)) => format!("{}…", &flat[..cut]),
        None => flat,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shell_wrapper_is_dropped() {
        let pwsh = r#""C:\\Users\\a\\pwsh.exe" -Command "rtk rg -n 'enum CommitGroup' crates""#;
        assert_eq!(short_command(pwsh), "rtk rg -n 'enum CommitGroup' crates");
        assert_eq!(short_command("bash -lc 'cargo test'"), "cargo test");
        assert_eq!(
            short_command("cargo   build\n--release"),
            "cargo build --release"
        );
        assert!(short_command(&"x".repeat(500)).ends_with('…'));
    }

    #[test]
    fn answers_stream_into_one_entry_until_a_break() {
        let mut chat = Session::default();
        chat.append_answer("Hel");
        chat.append_answer("lo");
        assert_eq!(chat.entries.len(), 1);
        assert_eq!(chat.entries[0].text, "Hello");
        chat.push(EntryKind::Note, "$ ls");
        chat.append_answer("next");
        assert_eq!(chat.entries.len(), 3);
        assert!(chat.entries[2].revision > chat.entries[0].revision);
    }
}
