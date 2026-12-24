//! 归档只改本地记录，工作树和 Agent 的会话文件都保留。

use std::time::Instant;

use super::{AgentHub, Record, TaskRow, TaskState};
use crate::chat::saved;

impl TaskRow {
    /// 记录 `r` 就是这一行的会话。
    pub fn matches(&self, r: &Record) -> bool {
        self.backend == r.backend && self.session.as_ref() == Some(&r.session)
    }
}

impl Record {
    /// 闲置满 `days` 天、可以自动归档；`rows` 里正开着或在做事的不算。
    pub fn expired(&self, now: u64, days: u16, rows: &[TaskRow]) -> bool {
        let last = self.updated.max(self.last_active);
        days > 0
            && !self.archived
            && !self.pinned
            && !self.unread
            && last != 0
            && now.saturating_sub(last) > u64::from(days) * 86400
            && !rows
                .iter()
                .any(|r| r.matches(self) && (r.window.is_some() || r.state != TaskState::Idle))
    }
}

impl AgentHub {
    /// 各窗口共用一个时钟，避免重复读文件。
    pub fn check_archive_due(&mut self) -> bool {
        let Some((last, days)) = self.archive_check else {
            return false;
        };
        if days == 0 || last.elapsed().as_secs() < 3600 {
            return false;
        }
        self.archive_check = Some((Instant::now(), days));
        self.archive_idle(days, saved::now())
    }

    /// 归档闲置满 `days` 天的会话，返回是否归档了什么。
    pub fn archive_idle(&mut self, days: u16, now: u64) -> bool {
        let mut saved = saved::Saved::load();
        if saved.newer {
            return false;
        }
        let mut changed = false;
        for i in 0..saved.sessions.len() {
            let record = &saved.sessions[i];
            if saved.protected(record) || !record.expired(now, days, &self.overview.sessions) {
                continue;
            }
            let same = |s: &super::Session| {
                s.backend == record.backend && s.record_id() == Some(&record.session)
            };
            if self
                .parked
                .iter()
                .any(|s| same(s) && (s.side || s.active() || s.task_state() != TaskState::Idle))
            {
                continue;
            }
            for mut session in self.parked.extract_if(.., |s| same(s)) {
                session.stop();
            }
            saved.sessions[i].archived = true;
            changed = true;
        }
        if changed {
            saved.store();
        }
        changed
    }
}
