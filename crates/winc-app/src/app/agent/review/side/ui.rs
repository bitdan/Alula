//! 追问在窗口里的部分：聊天面板在主会话和追问之间换来换去。

use alula_agent::chat::{Capability, Input};
use winc_editor::DocumentId;
use winc_i18n::t;

use super::super::{Purpose, Quote, Review};
use crate::app::agent::AgentFocus;
use crate::app::agent::chat::{Attachment, Restore, Session};
use crate::app::agent::hub::AgentHub;
use crate::app::{App, AuxTab, Focus};

/// 本窗口的追问会话。
#[derive(Debug, Default)]
pub(crate) struct SideLink {
    /// 追问会话的编号；还没问过时为 `None`。
    id: Option<u64>,
    /// 换成显示追问时，原来看着的会话。
    main: Option<u64>,
    /// 从哪个标签问的。
    doc: Option<DocumentId>,
}

impl Review {
    /// 面板显示追问时停放着的主会话。
    pub(in crate::app::agent::review) fn parked_main<'a>(
        &self,
        hub: &'a AgentHub,
    ) -> Option<&'a Session> {
        hub.parked().find(|s| Some(s.id) == self.side.main)
    }

    /// 停放着的本窗口的追问。
    pub(in crate::app::agent) fn parked_side<'a>(&self, hub: &'a AgentHub) -> Option<&'a Session> {
        hub.parked().find(|s| Some(s.id) == self.side.id)
    }
}

impl App {
    /// 「问 Agent」：在差异里选中的代码旁边打开输入框。
    pub(in crate::app) fn ask_about_diff(&mut self) {
        if !self.agent_wanted() {
            self.flash(t!("agent-chat-disabled"));
            return;
        }
        if !self.agent.chat.get().side
            && !self
                .agent
                .chat
                .get()
                .backend
                .supports(Capability::ReadOnlySession)
        {
            let agent = self.agent.chat.get().backend.name();
            self.flash(t!("agent-side-unsupported", agent = agent));
            return;
        }
        match self.review_quote() {
            Some((quote, anchor)) => self.open_review_input(Purpose::Ask, quote, anchor),
            None => self.flash(t!("agent-review-nothing")),
        }
    }

    /// 把对着 `quote` 的问题发到追问会话，聊天面板显示它；焦点不动。
    pub(in crate::app::agent::review) fn ask_side(&mut self, question: &str, quote: &Quote) {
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
        let mut chat = self.agent.chat.get_mut();
        chat.flow.enqueue(shown, vec![Input::Text(message)]);
        // 停过回答的，再问就是要接着发。
        chat.flow.deliver();
        drop(chat);
        self.agent.view.follow = true;
        if self.agent.chat.get().chat.is_none() {
            self.start_agent_chat(None);
        }
        self.flush_agent_queue();
        self.reveal_agent_panel();
        self.request_redraw();
    }

    /// 聊天面板换成显示追问会话，没有时新开一段；原来的会话停放起来接着跑。
    pub(in crate::app::agent::review) fn show_side_session(&mut self) {
        if self.agent.chat.get().side {
            return;
        }
        let parked = (self.agent.review.side.id)
            .and_then(|id| self.link.shared.agents.borrow_mut().take_id(id));
        let next = parked
            .filter(|s| s.backend == self.agent.chat.get().backend)
            .unwrap_or_else(|| {
                let mut next = self.agent.chat.get().fresh();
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
    pub(in crate::app::agent::review) fn reveal_agent_panel(&mut self) {
        self.show_talk();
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
    pub(in crate::app::agent::review) fn leave_side_session(&mut self) {
        if !self.agent.chat.get().side {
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
            let mut main = self.agent.chat.get().fresh();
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
        let Some((question, answer)) = self.agent.chat.get().last_answer() else {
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
