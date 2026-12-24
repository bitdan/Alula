//! 归档：窗口里的时机和操作。

use crate::app::agent::tasks::TaskRow;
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
        row.can_archive(Some(self.agent.chat.id))
    }

    /// 归档并结束会话进程，当前窗口改看新会话。
    pub(in crate::app::agent) fn archive_task(&mut self, row: &TaskRow) {
        if self.agent.chat.id != row.id {
            self.link.shared.agents.borrow_mut().archive_parked(row);
            return;
        }
        if !self.can_archive(row) {
            return;
        }
        let Some(id) = self.agent.chat.archive() else {
            return;
        };
        let mut next = self.agent.chat.fresh();
        next.restore = Restore::Nothing;
        next.dir = self.agent_cwd();
        let mut old = self.swap_agent_session(next);
        old.stop();
        self.sync_archive(old.backend, &id, true);
    }
}
