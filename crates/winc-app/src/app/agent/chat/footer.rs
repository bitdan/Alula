//! 每轮回答末尾的一行：这一轮用了多久、用掉多少 token，和「复制」这一轮的回答。
//!
//! 开始的时刻是发出问题（或 Agent 通知这一轮开始）的时候；这一轮结束时把用时记在这一轮最后
//! 一段回答上，没有回答（只用了工具）时不记。

use std::time::Duration;

use winc_i18n::t;

use super::{EntryKind, Session};
use crate::app::App;

impl Session {
    /// 这一轮结束：把用时记在这一轮最后一段回答上。
    pub(super) fn record_took(&mut self) {
        let tokens = self.flow.tokens.take();
        let Some(started) = self.flow.started.take() else {
            return;
        };
        let since = (self.entries.iter())
            .rposition(|e| e.kind == EntryKind::User)
            .map_or(0, |i| i + 1);
        let last = (self.entries[since..].iter())
            .rposition(|e| e.kind == EntryKind::Agent && !e.text.trim().is_empty());
        if let Some(i) = last {
            self.next_revision += 1;
            let entry = &mut self.entries[since + i];
            entry.took = Some(started.elapsed());
            entry.tokens = tokens;
            // 手机上的副本靠它知道这一段变了。
            entry.revision = self.next_revision;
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

/// token 数写短：`950`、`12.3k`、`1.25M`。
pub(crate) fn token_count(n: u64) -> String {
    match n {
        0..1_000 => n.to_string(),
        1_000..10_000 => format!("{:.1}k", n as f64 / 1e3),
        10_000..1_000_000 => format!("{}k", (n as f64 / 1e3).round() as u64),
        _ => format!("{:.2}M", n as f64 / 1e6),
    }
}

/// 一轮用掉的 token 的文字：送进去多少、生成多少。
pub(crate) fn tokens_text(usage: alula_agent::chat::TurnUsage) -> String {
    t!(
        "agent-chat-turn-tokens",
        input = token_count(usage.input),
        output = token_count(usage.output)
    )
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
        let mut chat = Session::default();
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
        app.agent_chat_event(alula_agent::chat::Event::TurnDone {
            status: "completed".into(),
            error: None,
        });
        crate::app::snapshot::shoot_if_asked(&mut app, "agent-answer-footer");
        let copy = (app.agent.view.hits.iter())
            .any(|(_, hit)| *hit == super::super::ChatHit::CopyAnswer(1));
        assert!(copy, "{:?}", app.agent.view.hits);
    }

    #[test]
    fn questions_sit_on_the_right_and_answers_on_the_left() {
        for dark in [false, true] {
            let mut app = crate::app::snapshot::blank_app(dark);
            app.agent.chat.saved_loaded = true;
            app.show_agent_chat_tab();
            let long = "把历史会话的搜索改成按标题和首条消息筛选，结果为空时写一句说明，".repeat(3);
            let chat = &mut app.agent.chat;
            chat.push(EntryKind::User, "391 是质数吗");
            chat.push(
                EntryKind::Agent,
                "**不是**，391 = 17 × 23。\n\n- 17 和 23 都是质数\n- 所以它只有这一种分解",
            );
            chat.push(EntryKind::User, long);
            chat.push(EntryKind::Agent, "先看 `history_search.rs` 现在怎么筛选。");
            chat.push(
                EntryKind::User,
                "运行 `cargo test`：\n\n```\ncargo test\n```",
            );
            let name = if dark {
                "agent-talk-dark"
            } else {
                "agent-talk"
            };
            crate::app::snapshot::shoot_if_asked(&mut app, name);
            let view = &app.agent.view;
            let (left, right) = (view.area.x + 12.0, view.area.right() - 12.0);
            let rows = |entry| view.runs.iter().filter(move |r| r.entry == entry);
            let end = |entry| rows(entry).map(|r| r.rect.right()).fold(0.0, f32::max);
            // 短的提问贴着右边，气泡跟着字收窄；长的折行，左边仍留着空。
            assert!(rows(0).all(|r| r.x > (left + right) / 2.0));
            assert!(rows(2).count() > 1);
            assert!(rows(2).all(|r| r.x > left + 20.0));
            for entry in [0, 2, 4] {
                assert!((end(entry) - (right - 14.0)).abs() < 1.0, "{entry}");
            }
            assert!(rows(1).next().is_some_and(|r| r.x == left));
        }
    }

    #[test]
    fn short_and_long_times_read_naturally() {
        assert!(took_text(Duration::from_millis(300)).contains('1'));
        let long = took_text(Duration::from_secs(125));
        assert!(long.contains('2') && long.contains('5'), "{long}");
    }
}
