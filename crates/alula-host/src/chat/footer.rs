//! 每轮回答末尾的一行：「复制」这一轮的回答，「分叉」，这一轮用了多久、用掉多少 token，多久以前
//! 答完的。续上的会话里 Agent 没留下时间的不写。
//!
//! 开始的时刻是发出问题（或 Agent 通知这一轮开始）的时候；这一轮结束时把用时记在这一轮最后
//! 一段回答上，没有回答（只用了工具）时不记。

use std::time::Duration;

use winc_i18n::t;

use alula_agent::chat::TurnEnd;

use super::{Entry, EntryKind, Session};

impl Session {
    /// 这一轮结束：把用时记在这一轮最后一段回答上。
    pub(super) fn record_took(&mut self) {
        let tokens = self.flow.tokens.take();
        let id = self.flow.answer.take();
        let Some(started) = self.flow.started.take() else {
            return;
        };
        let since = (self.entries.iter())
            .rposition(|e| e.kind == EntryKind::User)
            .map_or(0, |i| i + 1);
        let end = TurnEnd {
            at: Some(super::saved::now()),
            took: Some(started.elapsed()),
            id,
        };
        if let Some(entry) = self.end_turn(since, end) {
            entry.tokens = tokens;
        }
    }

    /// 续上的会话里，从第 `open` 段开始的一轮结束了；返回下一轮从第几段开始。
    pub(super) fn close_past_turn(&mut self, open: usize, end: TurnEnd) -> usize {
        self.end_turn(open, end);
        self.entries.len()
    }

    /// 把 `end` 记在第 `since` 段以后的最后一段回答上，返回那一段。
    fn end_turn(&mut self, since: usize, end: TurnEnd) -> Option<&mut Entry> {
        let last = (self.entries.get(since..)?.iter())
            .rposition(|e| e.kind == EntryKind::Agent && !e.text.trim().is_empty())?;
        self.next_revision += 1;
        let entry = &mut self.entries[since + last];
        entry.took = end.took;
        entry.end = Some(Box::new(end));
        // 手机上的副本靠它知道这一段变了。
        entry.revision = self.next_revision;
        Some(entry)
    }

    /// 压缩过了：以前的回答 Claude 不再读，不能再从那里分叉。
    pub(super) fn forget_answer_ids(&mut self) {
        for end in self.entries.iter_mut().filter_map(|e| e.end.as_mut()) {
            end.id = None;
        }
    }

    /// 第 `index` 段所在的这一轮的全部回答（Markdown 原文），段与段之间空一行。
    pub fn answer_text(&self, index: usize) -> String {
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
pub fn took_text(took: Duration) -> String {
    let secs = took.as_secs().max(1);
    if secs < 60 {
        t!("agent-chat-took-seconds", s = secs)
    } else {
        t!("agent-chat-took-minutes", m = secs / 60, s = secs % 60)
    }
}

/// token 数写短：`950`、`12.3k`、`1.25M`。
pub fn token_count(n: u64) -> String {
    match n {
        0..1_000 => n.to_string(),
        1_000..10_000 => format!("{:.1}k", n as f64 / 1e3),
        10_000..1_000_000 => format!("{}k", (n as f64 / 1e3).round() as u64),
        _ => format!("{:.2}M", n as f64 / 1e6),
    }
}

/// 一轮用掉的 token 的文字：送进去多少、生成多少。
pub fn tokens_text(usage: alula_agent::chat::TurnUsage) -> String {
    t!(
        "agent-chat-turn-tokens",
        input = token_count(usage.input),
        output = token_count(usage.output)
    )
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
    fn short_and_long_times_read_naturally() {
        assert!(took_text(Duration::from_millis(300)).contains('1'));
        let long = took_text(Duration::from_secs(125));
        assert!(long.contains('2') && long.contains('5'), "{long}");
    }
}
