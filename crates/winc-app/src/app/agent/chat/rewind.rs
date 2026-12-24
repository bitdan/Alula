//! 从某条提问处重来：分叉出一段只有它之前的历史的新会话，或者把这段会话回退到它之前。两种都把那条
//! 提问放回输入框，改了再发。入口在提问的右键菜单里。
//!
//! 靠的是 Agent 给每一轮的编号，记在开始这一轮的提问上（[`super::Entry`] 的 `turn`）。途中追加的
//! 提问、没有编号的老记录都没有入口。回退只去掉对话，改过的文件一律不动，所以先确认。

use alula_agent::chat::Capability;
use winc_i18n::t;

use super::records::SessionCommand;
use super::{Effect, EntryKind, Session};
use crate::app::agent::AgentEvent;
use crate::app::input::context_menu::{MenuCommand, MenuEntry};
use crate::app::lifecycle::alert::AlertButton;
use crate::app::{App, UserEvent};
use crate::field::TextField;

/// 分叉到哪条提问之前。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Before {
    /// 它开始的那一轮的编号。
    pub turn: String,
    /// 提问的文字，放进新会话的输入框。
    pub question: String,
}

/// `question` 放回输入框，写到一半的草稿接在后面。
fn put_back(input: &mut TextField, question: &str) {
    let draft = input.text().trim();
    let text = if draft.is_empty() {
        question.to_owned()
    } else {
        format!("{}\n\n{draft}", question.trim_end())
    };
    input.set_text(&text);
}

impl Session {
    /// 刚发出的提问开始的一轮编号是 `turn`。
    pub(super) fn turn_named(&mut self, turn: String) {
        if let Some(entry) = (self.flow.asking.take())
            .and_then(|at| self.entries.get_mut(at))
            .filter(|e| e.kind == EntryKind::User)
        {
            entry.turn = Some(turn);
        }
    }

    /// 第 `index` 段是能从它重来的提问。执行者的会话由指挥会话安排，不给。
    fn rewind_at(&self, index: usize) -> Option<Before> {
        if self.side || self.links.worker.is_some() || self.session.is_none() {
            return None;
        }
        let entry = (self.entries.get(index)).filter(|e| e.kind == EntryKind::User)?;
        Some(Before {
            turn: entry.turn.clone()?,
            question: entry.text.clone(),
        })
    }

    /// 现在能不能重来：没在回答，也没有等着答复的。
    fn can_rewind_now(&self) -> bool {
        !self.active() && !self.flow.opening && !self.flow.failed
    }

    /// 现在能不能回退：还要 Agent 开着。
    fn can_revert_now(&self) -> bool {
        self.can_rewind_now() && self.chat.is_some()
    }

    /// 开始一轮的提问里，编号是 `turn` 的那一段。
    fn turn_entry(&self, turn: &str) -> Option<usize> {
        (self.entries.iter()).position(|e| e.turn.as_deref() == Some(turn))
    }

    /// Agent 回退好了：去掉 `turn` 的提问和它以后的各段。
    pub(super) fn reverted(&mut self, turn: &str) -> Vec<Effect> {
        let Some(at) = self.turn_entry(turn) else {
            return Vec::new();
        };
        let question = self.entries[at].text.clone();
        self.close_fault();
        self.entries.truncate(at);
        self.flow.forget_after(at);
        self.thinking = None;
        self.live_commands.clear();
        self.plan.clear();
        self.agents.clear();
        // 用量要等下一轮才知道。
        self.context = None;
        self.unseen = None;
        self.push(EntryKind::Note, t!("agent-chat-reverted"));
        vec![Effect::PutBack(question), Effect::Follow]
    }

    /// 没有窗口在看时，提问放回留着的草稿里。
    pub(in crate::app::agent) fn put_back(&mut self, question: &str) {
        let draft = (self.draft).get_or_insert_with(|| (TextField::multiline(), Vec::new()));
        put_back(&mut draft.0, question);
    }
}

impl App {
    /// 右键菜单里从第 `entry` 段提问重来的几项；它不是能重来的提问时没有。
    pub(super) fn rewind_menu(&self, entry: Option<usize>) -> Vec<MenuEntry> {
        let chat = &self.agent.chat;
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
    pub(super) fn run_rewind(&mut self, command: SessionCommand, entry: Option<usize>) {
        let Some(before) = entry.and_then(|at| self.agent.chat.rewind_at(at)) else {
            return;
        };
        if !self.agent.chat.can_rewind_now() {
            self.flash(t!("agent-chat-rewind-busy"));
            return;
        }
        match command {
            SessionCommand::ForkHere => {
                let row = self.agent.chat.row(self.link.key);
                self.fork_row(&row, Some(before));
            }
            SessionCommand::Revert => self.ask_revert(before),
            _ => {}
        }
    }

    /// 问用户要不要回退。去掉的对话找不回来，默认的是「取消」。
    fn ask_revert(&mut self, before: Before) {
        let chat = &self.agent.chat;
        let Some(at) = chat.turn_entry(&before.turn) else {
            return;
        };
        let count = (chat.entries[at..].iter())
            .filter(|e| e.kind == EntryKind::User)
            .count();
        let line = before.question.lines().next().unwrap_or_default();
        let question: String = line.chars().take(60).collect();
        let id = chat.id;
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
        let chat = &self.agent.chat;
        // 确认期间可能换了会话，或又开始回答了。
        let sent = chat.id == id
            && chat.can_revert_now()
            && chat.turn_entry(turn).is_some()
            && chat.chat.as_ref().is_some_and(|c| c.revert(turn));
        if !sent {
            self.flash(t!("agent-chat-rewind-busy"));
        }
        self.request_redraw();
    }

    /// 回退好了：提问放回输入框，按对话的段号记着的显示状态作废。
    pub(super) fn put_back_question(&mut self, question: &str) {
        let view = &mut self.agent.view;
        view.forget_conversation();
        view.sel = None;
        put_back(&mut view.input, question);
        self.reset_blink();
    }
}

#[cfg(test)]
#[path = "rewind/tests.rs"]
mod tests;
