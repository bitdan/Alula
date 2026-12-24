//! 在窗口里请 Agent 写摘要，写好后换过去，摘要放进输入框的附件。

use std::sync::Arc;

use alula_agent::chat::Backend;
use winc_i18n::t;

use super::{OneShot, Session, Written, request_summary};
use crate::app::agent::chat::handoff::{PendingCarry, carry_read_error};
use crate::app::agent::chat::{Attachment, EntryKind};
use crate::app::agent::{AgentEvent, AgentFocus};
use crate::app::{App, UserEvent};

impl App {
    /// 请 Agent 总结这段会话，写好后只带着摘要换到 `to`。
    pub(in crate::app::agent::chat) fn summarize_agent_chat(&mut self, to: Backend) {
        let cwd = self.agent_cwd();
        let chat = &self.agent.chat;
        let from = chat.backend;
        if chat.busy() || chat.carrying.is_some() {
            return;
        }
        let (Some(id), Some(proxy)) = (
            chat.known_session().map(str::to_owned),
            self.link.proxy.clone(),
        ) else {
            return;
        };
        let writers =
            chat.summary_writers_with(|by| self.agent_program(by), chat.summary_writer(to), to);
        let program = self.agent_program(from);
        let pending = PendingCarry::new(chat, &cwd, &id, to);
        let alive = Arc::new(());
        // 会话放掉 `alive` 就是不要了。
        let watch = Arc::downgrade(&alive);
        let chat = &mut self.agent.chat;
        chat.carrying = Some(pending.clone());
        chat.summing = Some(alive);
        self.agent.view.follow = true;
        self.request_redraw();
        let window = self.link.key;
        winc_editor::background::spawn_blocking(move || {
            let cancelled = || watch.strong_count() == 0;
            let written = (|| {
                let items = if from == Backend::Antigravity {
                    alula_agent::sessions::conversation(&id, &cwd, program.as_deref())
                        .map_err(|e| carry_read_error(&e))
                } else {
                    alula_agent::carry::read(from, &id, &cwd)
                }
                .map_err(Some)?;
                request_summary(items, from, &writers, cancelled)
            })();
            let done = Box::new((pending, written));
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
        if matches!(written, Err(None)) {
            return;
        }
        let owned = self.agent.chat.carrying.as_ref() == Some(&pending);
        match (self.take_carry(from, &pending), written) {
            // 取消以后才到的，已经说过了。
            (Some(_), _) if !owned => {}
            (Some(reason), _) => self.summary_failed(pending.to, reason),
            (None, Ok(written)) => self.start_from_summary(pending.to, written),
            (None, Err(error)) => {
                self.summary_failed(pending.to, &error.unwrap_or_default());
            }
        }
        self.request_redraw();
    }

    fn summary_failed(&mut self, to: Backend, error: &str) {
        let text = t!("agent-chat-summary-failed", error = error, to = to.name());
        self.agent.chat.push(EntryKind::Error, text);
        self.agent.view.follow = true;
    }

    /// 另起一段 `to` 的会话，摘要显示在对话里，也放进输入框的附件。原会话停放起来。
    fn start_from_summary(&mut self, to: Backend, written: Written) {
        let chat = &self.agent.chat;
        let from = chat.backend;
        let next = chat.summarized(to, &written);
        self.show_agent_session(next);
        self.attach_summary(from, &written);
    }

    /// 摘要放进输入框的附件，启动新会话的 Agent。
    pub(in crate::app::agent::chat) fn attach_summary(&mut self, from: Backend, written: &Written) {
        let text = t!(
            "agent-chat-summary-context",
            from = from.name(),
            by = written.by.name(),
            summary = written.text.as_str()
        );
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

impl Session {
    /// 同 [`Session::summary_writers_with`]，各 Agent 的程序按窗口的设置；给 `pass` 用。
    pub(in crate::app::agent::chat) fn summary_writers(
        &self,
        app: &App,
        by: Backend,
        to: Backend,
    ) -> Vec<(Backend, OneShot)> {
        self.summary_writers_with(|by| app.agent_program(by), by, to)
    }
}
