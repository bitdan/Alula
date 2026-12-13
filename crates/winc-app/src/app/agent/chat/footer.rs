//! 每轮回答末尾的一行：这一轮用了多久，和「复制」这一轮的回答。
//!
//! 开始的时刻是发出问题（或 Agent 通知这一轮开始）的时候；这一轮结束时把用时记在这一轮最后
//! 一段回答上，没有回答（只用了工具）时不记。

use std::time::Duration;

use winc_i18n::t;

use super::{ChatState, EntryKind};
use crate::app::App;

impl ChatState {
    /// 这一轮结束：把用时记在这一轮最后一段回答上。
    pub(super) fn record_took(&mut self) {
        let Some(started) = self.flow.started.take() else {
            return;
        };
        let since = (self.entries.iter())
            .rposition(|e| e.kind == EntryKind::User)
            .map_or(0, |i| i + 1);
        let last = (self.entries[since..].iter())
            .rposition(|e| e.kind == EntryKind::Agent && !e.text.trim().is_empty());
        if let Some(i) = last {
            self.entries[since + i].took = Some(started.elapsed());
        }
    }

    /// 第 `index` 段所在的这一轮的全部回答（Markdown 原文），段与段之间空一行。
    pub(crate) fn answer_text(&self, index: usize) -> String {
        let end = (index + 1).min(self.entries.len());
        let start = (self.entries[..end].iter())
            .rposition(|e| e.kind == EntryKind::User)
            .map_or(0, |i| i + 1);
        (self.entries[start..end].iter())
            .filter(|e| e.kind == EntryKind::Agent && !e.text.trim().is_empty())
            .map(|e| e.text.trim_end())
            .collect::<Vec<_>>()
            .join("\n\n")
    }
}

/// 用时的文字：一分钟以内写秒，否则写分和秒。
pub(crate) fn took_text(took: Duration) -> String {
    let secs = took.as_secs().max(1);
    if secs < 60 {
        t!("agent-chat-took-seconds", s = secs)
    } else {
        t!("agent-chat-took-minutes", m = secs / 60, s = secs % 60)
    }
}

impl App {
    /// 点了第 `index` 段下面的「复制」：复制这一轮的回答。
    pub(super) fn copy_agent_answer(&mut self, index: usize) {
        let text = self.agent.chat.answer_text(index);
        if text.is_empty() {
            return;
        }
        self.set_clipboard(text, false);
        self.flash(t!("agent-chat-answer-copied"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_time_goes_on_the_last_answer_and_copy_takes_the_whole_turn() {
        let mut chat = ChatState::default();
        chat.push(EntryKind::User, "问一");
        chat.push(EntryKind::Agent, "旧回答");
        chat.push(EntryKind::User, "问二");
        chat.flow.started = Some(std::time::Instant::now());
        chat.push(EntryKind::Agent, "先看看");
        chat.push(EntryKind::Note, "用了工具");
        chat.push(EntryKind::Agent, "结论\n");
        chat.push(EntryKind::Agent, "");
        chat.record_took();
        let took: Vec<bool> = chat.entries.iter().map(|e| e.took.is_some()).collect();
        assert_eq!(took, [false, false, false, false, false, true, false]);
        assert!(chat.flow.started.is_none());
        assert_eq!(chat.answer_text(5), "先看看\n\n结论");
        assert_eq!(chat.answer_text(1), "旧回答");
    }

    #[test]
    fn a_finished_turn_shows_a_copy_button_under_its_answer() {
        let mut app = crate::app::snapshot::blank_app(false);
        app.agent.chat.saved_loaded = true;
        app.show_agent_chat_tab();
        app.agent.chat.push(EntryKind::User, "391 是质数吗");
        app.agent.chat.flow.begin_turn();
        app.agent
            .chat
            .push(EntryKind::Agent, "不是，391 = 17 × 23。");
        app.agent_chat_event(winc_agent::chat::Event::TurnDone {
            status: "completed".into(),
            error: None,
        });
        crate::app::snapshot::shoot_if_asked(&mut app, "agent-answer-footer");
        let copy = (app.agent.chat.hits.iter())
            .any(|(_, hit)| *hit == super::super::ChatHit::CopyAnswer(1));
        assert!(copy, "{:?}", app.agent.chat.hits);
    }

    #[test]
    fn short_and_long_times_read_naturally() {
        assert!(took_text(Duration::from_millis(300)).contains('1'));
        let long = took_text(Duration::from_secs(125));
        assert!(long.contains('2') && long.contains('5'), "{long}");
    }
}
