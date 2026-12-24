//! 归档：窗口里的时机和操作。

use crate::app::agent::tasks::{TaskRow, TaskState};
use std::time::Instant;

use crate::app::App;
use crate::app::agent::chat::{Restore, saved};

impl App {
    pub(crate) fn archive_days(&self) -> u16 {
        self.config.agent.archive_days.unwrap_or(7)
    }
    pub(in crate::app::agent) fn start_session_archive(&mut self) {
        if self.link.shared.agents.borrow().archive_check.is_none() {
            self.check_session_archive();
        }
    }

    pub(crate) fn check_session_archive(&mut self) {
        let days = self.archive_days();
        let mut hub = self.link.shared.agents.borrow_mut();
        if hub.archive_check.is_none() {
            crate::app::agent::chat::lead::recover();
            hub.restore_unopened_trees(&self.agent.chat);
        }
        if hub.archive_check.is_some_and(|(_, old)| old == days) {
            return;
        }
        hub.archive_check = Some((Instant::now(), days));
        if days != 0 {
            hub.archive_idle(days, saved::now());
        }
    }

    /// 只允许归档有编号、已停下且不在别的窗口显示的会话。
    pub(in crate::app::agent::tasks) fn can_archive(&self, row: &TaskRow) -> bool {
        row.session.is_some()
            && !matches!(
                row.state,
                TaskState::Running | TaskState::Asking | TaskState::Preparing
            )
            && (row.window.is_none() || row.id == self.agent.chat.id)
    }

    /// 归档并结束会话进程，当前窗口改看新会话。
    pub(in crate::app::agent) fn archive_task(&mut self, row: &TaskRow) {
        if !self.can_archive(row) {
            return;
        }
        let current = self.agent.chat.id == row.id;
        let mut hub = self.link.shared.agents.borrow_mut();
        let session = if current {
            &self.agent.chat
        } else if let Some(s) = hub.parked.iter().find(|s| s.id == row.id) {
            s
        } else {
            return;
        };
        if session.side || session.active() || session.task_state() == TaskState::Preparing {
            return;
        }
        let Some(id) = session.record_id().map(str::to_owned) else {
            return;
        };
        let backend = session.backend;
        if !saved::edit(backend, &id, |r| r.archived = true) {
            return;
        }
        let mut old = if current {
            let mut next = session.fresh();
            next.restore = Restore::Nothing;
            next.dir = self.agent_cwd();
            drop(hub);
            self.swap_agent_session(next)
        } else {
            let old = hub.take_id(row.id).unwrap();
            drop(hub);
            old
        };
        old.stop();
        self.sync_archive(backend, &id, true);
    }
}
