//! 「追问」：对着差异里选中的代码提问。
//!
//! 问题不进正在干活的主会话，而是发到另一段会话里（[`Session::side`]），每个窗口一段，接着问的
//! 排队。它是只读的：Claude 限制工具，Codex 用只读沙箱。追问不接 MCP，审批一律自动拒绝，也不进
//! 会话记录和任务总览。Windows 上若 Codex 未配置原生沙箱，追问会在发送问题前停止。
//!
//! 问了以后聊天面板换成显示追问，主会话停放到 [`AgentHub`] 接着跑，草稿也在；「返回差异」换回
//! 主会话。「用到主会话」把这一问一答作为附件带过去。

use alula_agent::chat::{Approval, Capability, Input, Question};
use winc_editor::DocumentId;
use winc_i18n::t;

use super::{Purpose, Quote};
use crate::app::agent::AgentFocus;
use crate::app::agent::chat::{Attachment, EntryKind, Restore, Session, approval_text};
use crate::app::agent::hub::AgentHub;
use crate::app::{App, AuxTab, Focus};

/// 本窗口的追问会话。
#[derive(Debug, Default)]
pub(super) struct SideLink {
    /// 追问会话的编号；还没问过时为 `None`。
    id: Option<u64>,
    /// 换成显示追问时，原来看着的会话。
    main: Option<u64>,
    /// 从哪个标签问的。
    doc: Option<DocumentId>,
}

impl super::Review {
    /// 面板显示追问时停放着的主会话。
    pub(super) fn parked_main<'a>(&self, hub: &'a AgentHub) -> Option<&'a Session> {
        hub.parked().find(|s| Some(s.id) == self.side.main)
    }

    /// 停放着的本窗口的追问。
    pub(in crate::app::agent) fn parked_side<'a>(&self, hub: &'a AgentHub) -> Option<&'a Session> {
        hub.parked().find(|s| Some(s.id) == self.side.id)
    }
}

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

impl App {
    /// 「问 Agent」：在差异里选中的代码旁边打开输入框。
    pub(in crate::app) fn ask_about_diff(&mut self) {
        if !self.agent_wanted() {
            self.flash(t!("agent-chat-disabled"));
            return;
        }
        if !self.agent.chat.side
            && !self
                .agent
                .chat
                .backend
                .supports(Capability::ReadOnlySession)
        {
            let agent = self.agent.chat.backend.name();
            self.flash(t!("agent-side-unsupported", agent = agent));
            return;
        }
        match self.review_quote() {
            Some((quote, anchor)) => self.open_review_input(Purpose::Ask, quote, anchor),
            None => self.flash(t!("agent-review-nothing")),
        }
    }

    /// 把对着 `quote` 的问题发到追问会话，聊天面板显示它；焦点不动。
    pub(super) fn ask_side(&mut self, question: &str, quote: &Quote) {
        self.sync_agent_folder();
        self.load_agent_saved();
        self.agent.review.side.doc = self.editor.active().map(|d| d.id);
        self.show_side_session();

        let path = self.agent_display_path(&quote.path);
        let message = t!(
            "agent-side-prompt",
            path = path,
            side = quote.side_text(),
            first = quote.first,
            last = quote.last,
            code = quote.text.as_str(),
            question = question
        );
        let shown = format!("{question}\n\n↳ {}", quote.label());
        let flow = &mut self.agent.chat.flow;
        flow.enqueue(shown, vec![Input::Text(message)]);
        // 停过回答的，再问就是要接着发。
        flow.deliver();
        self.agent.view.follow = true;
        if self.agent.chat.chat.is_none() {
            self.start_agent_chat(None);
        }
        self.flush_agent_queue();
        self.reveal_agent_panel();
        self.request_redraw();
    }

    /// 聊天面板换成显示追问会话，没有时新开一段；原来的会话停放起来接着跑。
    pub(super) fn show_side_session(&mut self) {
        if self.agent.chat.side {
            return;
        }
        let parked = (self.agent.review.side.id)
            .and_then(|id| self.link.shared.agents.borrow_mut().take_id(id));
        let next = parked
            .filter(|s| s.backend == self.agent.chat.backend)
            .unwrap_or_else(|| {
                let mut next = self.agent.chat.fresh();
                next.side = true;
                next.restore = Restore::Nothing;
                next.dir = self.agent_cwd();
                next
            });
        self.agent.review.side.id = Some(next.id);
        let main = self.swap_agent_session(next);
        self.agent.review.side.main = Some(main.id);
        self.link.shared.agents.borrow_mut().hold(main);
    }

    /// 打开聊天标签而不移动焦点。
    pub(super) fn reveal_agent_panel(&mut self) {
        if self.agent_chat_shown() {
            return;
        }
        let focus = self.focus;
        let dock = self.aux_tab_dock(AuxTab::Agent);
        self.hide_aux_tab(dock);
        self.agent.view.open = true;
        self.agent.view.in_panel = true;
        self.reveal_aux_panel(dock);
        self.set_focus(focus);
        self.relayout();
    }

    /// 聊天面板从追问换回原来的会话，追问停放起来。
    pub(super) fn leave_side_session(&mut self) {
        if !self.agent.chat.side {
            return;
        }
        let dir = self.agent_cwd();
        let main = {
            let mut hub = self.link.shared.agents.borrow_mut();
            (self.agent.review.side.main.take())
                .and_then(|id| hub.take_id(id))
                .or_else(|| hub.take(&dir))
        };
        let main = main.unwrap_or_else(|| {
            let mut main = self.agent.chat.fresh();
            main.dir = dir;
            main
        });
        // 刚问、还没发出去的追问是空白的，也要留着。
        let side = self.swap_agent_session(main);
        self.link.shared.agents.borrow_mut().hold(side);
    }

    /// 结束追问：换了目录、窗口要关了。
    pub(in crate::app::agent) fn drop_side_session(&mut self) {
        self.leave_side_session();
        if let Some(id) = std::mem::take(&mut self.agent.review.side).id {
            self.link.shared.agents.borrow_mut().take_id(id);
        }
        self.agent.review.input = None;
    }

    /// 「返回差异」：面板换回主会话，回到问问题的那个标签。
    pub(in crate::app::agent) fn return_to_diff(&mut self) {
        self.leave_side_session();
        let doc = self.agent.review.side.doc;
        if let Some(index) = doc.and_then(|id| self.editor.index_of(id)) {
            self.activate_tab(index);
            self.set_focus(Focus::Editor);
        }
        self.request_redraw();
    }

    /// 「用到主会话」：最近一问一答作为附件放进主会话的输入框。
    pub(in crate::app::agent) fn use_side_answer(&mut self) {
        let Some((question, answer)) = self.agent.chat.last_answer() else {
            return;
        };
        self.leave_side_session();
        let answer = Attachment::Answer { question, answer };
        if !self.agent.view.attachments.contains(&answer) {
            self.agent.view.attachments.push(answer);
        }
        self.set_focus(Focus::Agent(AgentFocus::Input));
        self.request_redraw();
    }
}
