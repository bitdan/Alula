//! 归档：窗口里的时机和操作。

use crate::app::agent::tasks::TaskRow;
use std::time::Instant;

use winc_i18n::t;

use crate::app::agent::AgentEvent;
use crate::app::agent::chat::{Restore, saved};
use crate::app::lifecycle::alert::AlertButton;
use crate::app::{App, UserEvent};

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
            hub.restore_unopened_trees(self.agent.chat.seat());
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
        row.can_archive(Some(self.agent.chat.get().id))
    }

    /// 归档 `row`；会结束正在跑的后台任务时先问用户。
    pub(in crate::app::agent) fn ask_archive_task(&mut self, row: &TaskRow) {
        if !self.can_archive(row) || !self.ends_background(&row.into()) {
            self.archive_task(row);
            return;
        }
        let id = row.id;
        let name: String = (row.title.lines().next().unwrap_or_default().chars())
            .take(60)
            .collect();
        self.show_alert(
            &t!("agent-session-archive-confirm", name = name),
            t!("agent-session-archive-background"),
            vec![
                AlertButton::destructive(t!("agent-session-archive")),
                AlertButton::cancel(t!("common-cancel")),
            ],
            None,
            move |i, _| (i == 0).then_some(UserEvent::Agent(AgentEvent::Archive(id))),
        );
    }

    /// 确认了归档会话 `id`；确认期间它可能又开始回答，或者已经不在了，那时不归档。
    pub(in crate::app::agent) fn archive_confirmed(&mut self, id: u64) {
        if let Some(row) = self.agent_task_by_id(id) {
            self.archive_task(&row);
            self.request_redraw();
        }
    }

    /// 归档并结束会话进程，当前窗口改看新会话。
    pub(in crate::app::agent) fn archive_task(&mut self, row: &TaskRow) {
        if self.agent.chat.get().id != row.id {
            self.link.shared.agents.borrow_mut().archive_parked(row);
            return;
        }
        if !self.can_archive(row) {
            return;
        }
        let Some(id) = self.agent.chat.get().archive() else {
            return;
        };
        let mut next = self.agent.chat.get().fresh();
        next.restore = Restore::Nothing;
        next.dir = self.agent_cwd();
        let mut old = self.swap_agent_session(next);
        old.stop();
        self.sync_archive(old.backend, &id, true);
    }
}
