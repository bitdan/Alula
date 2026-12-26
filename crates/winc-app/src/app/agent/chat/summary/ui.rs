//! 在窗口里请 Agent 写摘要，写好后换过去，摘要放进输入框的附件。

use alula_agent::chat::Backend;

use super::{Summed, Written};
use crate::app::agent::chat::Attachment;
use crate::app::agent::chat::handoff::PendingCarry;
use crate::app::agent::{AgentEvent, AgentFocus};
use crate::app::{App, UserEvent};

impl App {
    /// 请 Agent 总结这段会话，写好后只带着摘要换到 `to`。
    pub(in crate::app::agent::chat) fn summarize_agent_chat(&mut self, to: Backend) {
        let Some(proxy) = self.link.proxy.clone() else {
            return;
        };
        let (cwd, settings) = (self.agent_cwd(), self.agent_settings());
        let Some(job) = self.agent.chat.get_mut().begin_summary(to, &cwd, &settings) else {
            return;
        };
        self.agent.view.follow = true;
        self.request_redraw();
        let window = self.link.key;
        winc_editor::background::spawn_blocking(move || {
            let written = job.run();
            let done = Box::new((job.pending, written));
            let _ = proxy.send_event(UserEvent::Agent(AgentEvent::CarrySummary(window, done)));
        });
    }

    /// 摘要写好了，或者没写成（取消时原因为 `None`，取消的时候已经说过）。会话在这期间动过就不用。
    pub(crate) fn agent_carry_summary(
        &mut self,
        from: Option<crate::winc::WindowKey>,
        pending: PendingCarry,
        written: Result<Written, Option<String>>,
    ) {
        let cwd = self.agent_cwd();
        let here = self.sent_from_here(from);
        let done = (self.agent.chat.get_mut()).summary_done(here, &cwd, &pending, written);
        match done {
            Summed::Ignored => {}
            Summed::Failed => self.agent.view.follow = true,
            Summed::Ready(written) => self.start_from_summary(pending.to, written),
        }
        self.request_redraw();
    }

    /// 另起一段 `to` 的会话，摘要显示在对话里，也放进输入框的附件。原会话停放起来。
    fn start_from_summary(&mut self, to: Backend, written: Written) {
        let chat = self.agent.chat.get();
        let from = chat.backend;
        let next = chat.summarized(to, &written);
        drop(chat);
        self.show_agent_session(next);
        self.attach_summary(from, &written);
    }

    /// 摘要放进输入框的附件，启动新会话的 Agent。
    pub(in crate::app::agent::chat) fn attach_summary(&mut self, from: Backend, written: &Written) {
        let text = written.context(from);
        let view = &mut self.agent.view;
        view.attachments.push(Attachment::Summary { from, text });
        // 从摘要的开头看起。
        view.follow = false;
        self.save_agent_choices();
        if self.agent_chat_shown() {
            self.warm_agent_chat();
        }
    }

    /// 点了交接摘要的标签：全文放进输入框，用户直接改。
    pub(in crate::app::agent::chat) fn edit_agent_summary(&mut self, index: usize) {
        let view = &mut self.agent.view;
        let Some(Attachment::Summary { text, .. }) = view.attachments.get(index) else {
            return;
        };
        let typed = view.input.text().trim_end();
        let text = format!("{text}\n\n---\n\n{typed}");
        view.attachments.remove(index);
        view.input.set_text(&text);
        self.set_focus(crate::app::Focus::Agent(AgentFocus::Input));
        self.request_redraw();
    }
}
