//! 右侧辅助栏的「Agent」聊天：Claude Code 和 Codex 用同一个界面（协议见 `alula_agent::chat`）。
//!
//! 这里是界面的状态和动作，绘制在 `crate::view::agent_chat`：
//!
//! - 顶上一行切换 Agent（换了就开新的对话）、新对话、在编辑器中打开整段对话、停止回答；
//! - 中间是对话，回答边到边追加；滚到最底下时跟着新内容走；
//! - 审批卡片（运行命令、改文件、用别的工具）在输入框上面，点「允许」或「拒绝」；
//! - 底下是多行输入框：`Enter` 发送，`Shift+Enter` 换行。编辑区的当前标签有选中的代码时随问题一起
//!   发出（输入框上方写着带了哪一段），当前标签是图片时附上图片。
//!
//! 打开面板时预先启动 Agent。续上沿用原编号，分叉另取编号，见 fork。

mod acp;
mod activity;
mod add;
mod attach;
mod context;
pub(crate) mod draft;
pub(crate) mod fault;
pub(crate) mod find;
mod flow;
pub(crate) mod fold;
mod footer;
pub(crate) mod fork;
pub(crate) mod handoff;
pub(crate) mod handoff_file;
pub(crate) mod lead;
#[cfg(test)]
mod look_tests;
mod mention;
mod menu_keys;
mod models;
mod no_plan;
mod options;
mod panel;
pub(crate) mod pass;
mod paste;
pub(crate) mod phone;
mod plan;
mod question;
pub(crate) mod records;
pub(crate) mod refs;
pub(crate) mod remote;
mod resume;
pub(in crate::app::agent) mod rewind;
pub(super) mod saved;
mod select;
mod session;
mod status;
pub(crate) mod summary;
mod switch;
mod tips;
mod tools;
mod ui;
mod unasked;
mod wording;

pub(crate) use acp::SessionMenus;
pub(crate) use add::attach_title;
pub(crate) use draft::Attachment;
pub(crate) use footer::{tokens_text, took_text};
pub(crate) use mention::MENTION_ROWS;
pub(crate) use options::{ChatMenu, MenuItem, MenuKind, mode_label};
pub(crate) use panel::{ChatView, DelegationScroll};
pub(crate) use plan::{limit_window, resets_text};
pub(crate) use question::Asking;
pub(crate) use resume::limit_row_text;
pub(crate) use saved::now as saved_now;
pub(in crate::app::agent) use saved::saved_name;
pub(crate) use saved::{Record, forget, raised, remember, take_back};
#[cfg(test)]
pub(in crate::app::agent) use saved::{load_saved, use_file_for_test};
pub(crate) use select::{ChatPoint, ChatRun, chars_in};
pub(in crate::app::agent) use session::clean_name;
pub(crate) use session::{Effect, Restore, Session};
pub(crate) use status::{AgentRun, Strip, ago};
pub(crate) use tips::has_tip;
pub(crate) use tools::Tool;
pub(crate) use ui::ChatHit;

use alula_agent::chat::ApprovalKind;
use winc_i18n::t;

/// 随提问带上的选中代码最多这么多字符。
pub(in crate::app::agent) const CONTEXT_LIMIT: usize = 20_000;

/// 命令行最多显示这么多字符。
const COMMAND_LIMIT: usize = 160;

/// 对话里的一段。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Entry {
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
    /// 这个提问开始的那一轮的编号，见 `rewind`；途中追加的、Agent 没给编号的没有。
    pub turn: Option<String>,
    /// 从这一段起连着的几个工具块折成的一行点开了，见 `fold`。
    pub unfolded: bool,
    /// 手机上发来的提问：手机给的编号，它据此认出自己发的，见 `crate::app::agent::phone`。
    pub sent: Option<String>,
}

/// 对话里一段的种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EntryKind {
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

/// 审批要做的事，一句话。
pub(crate) fn approval_text(what: &ApprovalKind) -> String {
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
        ApprovalKind::Plan => t!("agent-chat-ask-plan").to_owned(),
    }
}

/// 去掉 Agent 套在命令外面的 shell（`"…\\pwsh.exe" -Command "…"`、`bash -lc '…'`），截短，换行
/// 换成空格，只留真正要跑的命令。
pub(crate) fn short_command(command: &str) -> String {
    let inner = [" -Command ", " -lc ", " -c "]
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
        });
    let flat = inner.split_whitespace().collect::<Vec<_>>().join(" ");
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
