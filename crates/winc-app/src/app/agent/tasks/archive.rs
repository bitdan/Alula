//! 归档只改本地记录，工作树和 Agent 的会话文件都保留。

use std::time::Instant;

use super::{AgentHub, App, Record, TaskRow, TaskState};
use crate::app::agent::chat::{Restore, saved};

impl TaskRow {
    pub(in crate::app::agent) fn matches(&self, r: &Record) -> bool {
        self.backend == r.backend && self.session.as_ref() == Some(&r.session)
    }
}

impl Record {
    fn expired(&self, now: u64, days: u16, rows: &[TaskRow]) -> bool {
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
    pub(crate) fn check_archive_due(&mut self) -> bool {
        let Some((last, days)) = self.archive_check else {
            return false;
        };
        if days == 0 || last.elapsed().as_secs() < 3600 {
            return false;
        }
        self.archive_check = Some((Instant::now(), days));
        self.archive_idle(days, saved::now())
    }

    fn archive_idle(&mut self, days: u16, now: u64) -> bool {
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
    pub(super) fn can_archive(&self, row: &TaskRow) -> bool {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::agent::{chat::EntryKind, hub::tests::opened, tasks::Line};
    use crate::winc::Winc;

    #[test]
    fn only_seen_idle_sessions_with_known_age_expire() {
        let dir = tempfile::tempdir().unwrap();
        saved::use_file_for_test(Some(dir.path().join("chat.json")));
        let mut w = Winc::new(None, None);
        let key = w.add_detached(opened(dir.path()));
        let app = w.app(key);
        app.sync_agent_folder();
        let chat = &mut app.agent.chat;
        chat.session = Some("x".into());
        chat.push_for_test(EntryKind::User, "hello");
        saved::remember(chat, None);
        let mut r = saved::Saved::load().sessions.remove(0);
        r.updated = 1;
        let now = 86402;
        assert!(!r.expired(now, 0, &[]));
        assert!(!r.expired(now - 1, 1, &[]));
        assert!(!r.expired(now, 1, &[chat.row(Some(key))]));
        let mut row = chat.row(None);
        for state in [
            TaskState::Asking,
            TaskState::Running,
            TaskState::Preparing,
            TaskState::Failed,
            TaskState::Done,
        ] {
            row.state = state;
            assert!(!r.expired(now, 1, std::slice::from_ref(&row)));
        }
        row.state = TaskState::Idle;
        assert!(r.expired(now, 1, &[row]));
        r.pinned = true;
        assert!(!r.expired(now, 1, &[]));
        r.pinned = false;
        r.unread = true;
        assert!(!r.expired(now, 1, &[]));
        r.unread = false;
        r.updated = 0;
        assert!(!r.expired(now, 1, &[]));
        r.last_active = 1;
        assert!(r.expired(now, 1, &[]));
        app.new_agent_session();
        saved::edit(r.backend, "x", |r| r.updated = 1);
        let mut hub = app.link.shared.agents.borrow_mut();
        hub.archive_idle(1, now);
        assert!(hub.parked.is_empty());
        assert!(saved::Saved::load().sessions[0].archived);
        saved::use_file_for_test(None);
    }

    #[test]
    fn opening_or_clearing_a_flag_restarts_the_full_idle_period() {
        use crate::app::agent::chat::records::{SessionCommand, SessionTarget};
        use crate::app::input::context_menu::MenuCommand;
        use SessionCommand::{Archive, Open, Pin, Unread};

        let dir = tempfile::tempdir().unwrap();
        saved::use_file_for_test(Some(dir.path().join("chat.json")));
        let mut app = opened(dir.path());
        app.sync_agent_folder();
        let backend = app.agent.chat.backend;
        for id in ["old", "new"] {
            app.agent.chat.session = Some(id.into());
            saved::remember(&app.agent.chat, None);
        }
        app.new_agent_session();
        let target = SessionTarget {
            backend,
            session: "old".into(),
        };
        for command in [Archive(false), Pin(false), Unread(false), Open] {
            saved::edit(backend, "old", |r| {
                r.updated = 1;
                r.last_active = 0;
                r.archived = matches!(command, Archive(false) | Open);
                r.pinned = matches!(command, Pin(false));
                r.unread = matches!(command, Unread(false));
            });
            app.refresh_agent_records();
            let before = saved::now();
            app.run_agent_session_menu(MenuCommand::AgentSession(command), target.clone());
            let saved = saved::Saved::load();
            let r = &saved.sessions[1];
            assert_eq!(r.session, "old");
            assert_eq!(r.updated, 1);
            assert!(r.last_active >= before, "{command:?}");
            let end = r.last_active + 7 * 86400;
            assert!(!r.expired(end, 7, &[]), "{command:?}");
            assert!(r.expired(end + 1, 7, &[]), "{command:?}");
        }
        saved::use_file_for_test(None);
    }

    #[test]
    fn live_archive_checks_owner_and_activity_then_opens_as_read() {
        let dir = tempfile::tempdir().unwrap();
        saved::use_file_for_test(Some(dir.path().join("chat.json")));
        let mut w = Winc::new(None, None);
        let key = w.add_detached(opened(dir.path()));
        let app = w.app(key);
        app.sync_agent_folder();
        let chat = &mut app.agent.chat;
        chat.session = Some("x".into());
        chat.push_for_test(EntryKind::User, "hello");
        saved::remember(chat, None);
        let row = chat.row(Some(key));
        let other = w.add_detached(opened(dir.path()));
        assert!(!w.app(other).can_archive(&row));
        let app = w.app(key);
        for state in [TaskState::Running, TaskState::Asking, TaskState::Preparing] {
            app.archive_task(&TaskRow {
                state,
                ..row.clone()
            });
            assert_eq!(app.agent.chat.id, row.id);
        }
        app.archive_task(&row);
        assert_ne!(app.agent.chat.id, row.id);
        assert_eq!(app.agent.chat.restore, Restore::Nothing);
        assert!(app.agent.chat.entries.is_empty());
        saved::edit(row.backend, "x", |r| r.unread = true);
        app.agent.tasks.search.set_text("hello");
        app.session_search_changed();
        let lines = app.agent_session_lines();
        assert!(matches!(lines.as_slice(), [Line::Archived(1, true)]));
        app.open_agent_line(&lines[0]);
        let lines = app.agent_session_lines();
        assert!(matches!(
            lines.as_slice(),
            [
                Line::Back(_),
                Line::Project { count: 1, .. },
                Line::Saved(_)
            ]
        ));
        app.open_agent_line(&lines[2]);
        let r = &saved::Saved::load().sessions[0];
        assert!(!r.archived && !r.unread);
        app.refresh_agent_records();
        let empty = |app: &App| {
            let lines = app.agent_session_lines();
            let [Line::Back(_), Line::Empty(note)] = lines.as_slice() else {
                panic!("{lines:?}")
            };
            *note
        };
        assert_eq!(empty(app), winc_i18n::t!("agent-chat-no-matching-sessions"));
        app.agent.tasks.search.set_text("");
        assert_eq!(empty(app), winc_i18n::t!("agent-sessions-archive-empty"));
        saved::use_file_for_test(None);
    }

    #[test]
    fn parked_session_can_be_marked_read_reopened_and_archived() {
        use crate::app::{agent::tasks::TaskCommand, input::context_menu::MenuCommand};
        let dir = tempfile::tempdir().unwrap();
        saved::use_file_for_test(Some(dir.path().join("chat.json")));
        let mut w = Winc::new(None, None);
        let key = w.add_detached(opened(dir.path()));
        let app = w.app(key);
        app.sync_agent_folder();
        let chat = &mut app.agent.chat;
        chat.session = Some("x".into());
        chat.push_for_test(EntryKind::User, "hello");
        saved::remember(chat, None);
        let id = chat.id;
        app.new_agent_session();
        w.settle_for_test();
        let run = |w: &mut Winc, cmd| {
            let app = w.app(key);
            app.refresh_agent_records();
            app.run_agent_task_menu(MenuCommand::AgentTask(cmd), id);
            w.settle_for_test();
        };
        for on in [true, false, true] {
            run(&mut w, TaskCommand::Unread(on));
            assert_eq!(saved::Saved::load().sessions[0].unread, on);
        }
        run(&mut w, TaskCommand::Open);
        assert!(!saved::Saved::load().sessions[0].unread);
        w.app(key).new_agent_session();
        w.settle_for_test();
        run(&mut w, TaskCommand::Archive);
        assert!(saved::Saved::load().sessions[0].archived);
        assert!(
            w.app(key)
                .link
                .shared
                .agents
                .borrow()
                .parked
                .iter()
                .all(|s| s.id != id)
        );
        saved::use_file_for_test(None);
    }
}
