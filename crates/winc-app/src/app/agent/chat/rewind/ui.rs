//! 提问的右键菜单、回退前的确认，和把提问放回输入框。

use crate::app::agent::chat::EntryKind;
use alula_agent::chat::Capability;
use winc_i18n::t;

use super::{Before, put_back};
use crate::app::agent::AgentEvent;
use crate::app::agent::chat::records::SessionCommand;
use crate::app::input::context_menu::{MenuCommand, MenuEntry};
use crate::app::lifecycle::alert::AlertButton;
use crate::app::{App, UserEvent};

impl App {
    /// 右键菜单里从第 `entry` 段提问重来的几项；它不是能重来的提问时没有。
    pub(in crate::app::agent::chat) fn rewind_menu(&self, entry: Option<usize>) -> Vec<MenuEntry> {
        let chat = self.agent.chat.get();
        if entry.and_then(|at| chat.rewind_at(at)).is_none() {
            return Vec::new();
        }
        let item = |c, on| MenuEntry::Item(MenuCommand::AgentSession(c), on);
        let mut menu = Vec::new();
        if chat.backend.supports(Capability::ForkAtQuestion) {
            menu.push(item(SessionCommand::ForkHere, chat.can_rewind_now()));
        }
        if chat.backend.supports(Capability::Revert) && chat.can_revert {
            menu.push(item(SessionCommand::Revert, chat.can_revert_now()));
        }
        if !menu.is_empty() {
            menu.insert(0, MenuEntry::Separator);
        }
        menu
    }

    /// 点了 [`App::rewind_menu`] 里的一项。
    pub(in crate::app::agent::chat) fn run_rewind(
        &mut self,
        command: SessionCommand,
        entry: Option<usize>,
    ) {
        let Some(before) = entry.and_then(|at| self.agent.chat.get().rewind_at(at)) else {
            return;
        };
        if !self.agent.chat.get().can_rewind_now() {
            self.flash(t!("agent-chat-rewind-busy"));
            return;
        }
        match command {
            SessionCommand::ForkHere => {
                let row = self.agent.chat.get().row(self.agent_window());
                self.fork_row(&row, Some(before.into()));
            }
            SessionCommand::Revert => self.ask_revert(before),
            _ => {}
        }
    }

    /// 点了第 `index` 段回答下面的「分叉」。
    pub(in crate::app::agent::chat) fn fork_agent_answer(&mut self, index: usize) {
        let Some(start) = self.agent.chat.get().fork_after(index) else {
            return;
        };
        if !self.agent.chat.get().can_rewind_now() {
            self.flash(t!("agent-chat-rewind-busy"));
            return;
        }
        let row = self.agent.chat.get().row(self.agent_window());
        self.fork_row(&row, Some(start));
    }

    /// 问用户要不要回退。去掉的对话找不回来，默认的是「取消」。
    pub(super) fn ask_revert(&mut self, before: Before) {
        let chat = self.agent.chat.get();
        let Some(at) = chat.turn_entry(&before.turn) else {
            return;
        };
        let count = (chat.entries[at..].iter())
            .filter(|e| e.kind == EntryKind::User)
            .count();
        let line = before.question.lines().next().unwrap_or_default();
        let question: String = line.chars().take(60).collect();
        let id = chat.id;
        drop(chat);
        self.show_alert(
            &t!("agent-chat-revert-confirm", question = question),
            &t!("agent-chat-revert-detail", count = count),
            vec![
                AlertButton::cancel(t!("common-cancel")),
                AlertButton::destructive(t!("agent-chat-revert-do")),
            ],
            None,
            move |i, _| {
                (i == 1).then(|| UserEvent::Agent(AgentEvent::Revert(id, before.turn.clone())))
            },
        );
    }

    /// 确认了把会话 `id` 回退到 `turn` 之前。
    pub(in crate::app::agent) fn revert_agent_chat(&mut self, id: u64, turn: &str) {
        let chat = self.agent.chat.get();
        // 确认期间可能换了会话，或又开始回答了。
        let sent = chat.id == id && chat.revert(turn);
        drop(chat);
        if !sent {
            self.flash(t!("agent-chat-rewind-busy"));
        }
        self.request_redraw();
    }

    /// 回退好了：提问放回输入框，按对话的段号记着的显示状态作废。
    pub(in crate::app::agent::chat) fn put_back_question(&mut self, question: &str) {
        self.conversation_cut();
        let view = &mut self.agent.view;
        let text = put_back(view.input.text(), question);
        view.input.set_text(&text);
        self.reset_blink();
    }

    /// 对话少了一截：按段号记着的显示状态作废，输入框不动。
    pub(in crate::app::agent::chat) fn conversation_cut(&mut self) {
        let view = &mut self.agent.view;
        view.forget_conversation();
        view.sel = None;
    }
}
