//! 「追问」：对着差异里选中的代码提问。
//!
//! 问题不进正在干活的主会话，而是发到另一段会话里（[`Session::side`]），每个窗口一段，接着问的
//! 排队。它是只读的：Claude 限制工具，Codex 用只读沙箱。追问不接 MCP，审批一律自动拒绝，也不进
//! 会话记录和任务总览。Windows 上若 Codex 未配置原生沙箱，追问会在发送问题前停止。
//!
//! 问了以后聊天面板换成显示追问，主会话停放到 [`AgentHub`] 接着跑，草稿也在；「返回差异」换回
//! 主会话。「用到主会话」把这一问一答作为附件带过去。

use alula_agent::chat::{Approval, Question};
use winc_i18n::t;

use crate::app::agent::chat::{EntryKind, Session, approval_text};

mod ui;
pub(super) use ui::SideLink;

impl Session {
    /// 追问里 Agent 要审批的一律拒绝，不显示卡片。
    pub(in crate::app::agent) fn refuse_side_approval(&mut self, approval: &Approval) {
        if let Some(chat) = &self.chat {
            chat.refuse(&approval.id, t!("agent-side-refused-reason"));
        }
        let what = approval_text(&approval.what);
        self.push(EntryKind::Note, t!("agent-side-refused", what = what));
    }

    /// 追问里 Agent 反过来问的不答：让它直接回答。
    pub(in crate::app::agent) fn skip_side_question(&mut self, question: &Question) {
        if let Some(chat) = &self.chat {
            chat.answer(&question.id, None);
        }
        self.push(EntryKind::Note, t!("agent-chat-question-skipped"));
    }

    /// 闲久了结束过进程的追问重新启动：它不记得前面说过什么，告诉用户。
    pub(in crate::app::agent) fn note_side_restart(&mut self) {
        if self.entries.iter().any(|e| e.kind == EntryKind::User) {
            self.push(EntryKind::Note, t!("agent-side-restarted"));
        }
    }

    /// 最近一问和它的回答；还没答时为 `None`。
    fn last_answer(&self) -> Option<(String, String)> {
        let at = (self.entries.iter()).rposition(|e| e.kind == EntryKind::User)?;
        let answer: Vec<&str> = (self.entries[at + 1..].iter())
            .filter(|e| e.kind == EntryKind::Agent)
            .map(|e| e.text.trim())
            .collect();
        (!answer.is_empty()).then(|| (self.entries[at].text.clone(), answer.join("\n\n")))
    }

    /// 能「用到主会话」：答完了最近的一问。
    pub(crate) fn side_answered(&self) -> bool {
        self.side && !self.busy() && self.last_answer().is_some()
    }
}
