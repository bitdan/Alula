//! 归档只改本地记录，工作树和 Agent 的会话文件都保留。

use std::time::Instant;

use alula_agent::sessions::Change;

use super::{AgentHub, Record, Session, TaskRow, TaskState};
use crate::chat::saved;

impl TaskRow {
    /// 能归档：有编号、已停下，且不在 `here`（归档的窗口正在看的会话）以外的窗口里显示。
    pub fn can_archive(&self, here: Option<u64>) -> bool {
        self.session.is_some()
            && !matches!(
                self.state,
                TaskState::Running | TaskState::Asking | TaskState::Preparing
            )
            && (self.window.is_none() || Some(self.id) == here)
    }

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

impl Session {
    /// 已停下，能归档；有没有编号另外看。
    pub(crate) fn can_archive(&self) -> bool {
        !self.side && !self.active() && self.task_state() != TaskState::Preparing
    }

    /// 把记录标成归档，返回它在 Agent 那边的编号；正忙着、没有编号或记录写不进时为 `None`。归档后由
    /// 主人结束它的进程。
    pub fn archive(&self) -> Option<String> {
        if !self.can_archive() {
            return None;
        }
        let id = self.record_id()?.to_owned();
        saved::edit(self.backend, &id, |r| r.archived = true).then_some(id)
    }
}

impl AgentHub {
    /// 用户归档停放着的 `row`：结束进程，告诉 Agent。返回是否归档了。
    pub fn archive_parked(&mut self, row: &TaskRow) -> bool {
        row.can_archive(None) && self.archive_by_id(row.id)
    }

    /// 归档停放着的会话 `id`，同 [`AgentHub::archive_parked`]。
    pub(crate) fn archive_by_id(&mut self, id: u64) -> bool {
        let Some(at) = self.parked.iter().position(|s| s.id == id) else {
            return false;
        };
        let Some(id) = self.parked[at].archive() else {
            return false;
        };
        let mut old = self.parked.remove(at);
        old.stop();
        self.sync(old.backend, &id, Change::Archive(true));
        true
    }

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
            let same =
                |s: &Session| s.backend == record.backend && s.record_id() == Some(&record.session);
            if self
                .parked
                .iter()
                .any(|s| same(s) && (s.side || s.has_work() || s.task_state() != TaskState::Idle))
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
