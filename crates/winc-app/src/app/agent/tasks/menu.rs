//! 「任务」视图的右键菜单：打开、在新窗口打开、停止回答、移除任务。
//!
//! 移除任务（只对工作树任务）：会话在回答或等你处理时先要停下。然后结束 Agent 的进程（它的工作
//! 目录在工作树里，Windows 上占着目录就移不走），走位置选择器「移除工作树」的同一套流程：工作树在
//! 别的窗口开着时先请用户关掉，检查没提交的改动和没合并的提交，确认后目录移到废纸篓。工作树没了
//! 以后，会话从总览里去掉、记录删掉，不能再续（`Winc::settle_agents` 每次看一眼目录还在不在）。

use std::path::PathBuf;
use std::time::{Duration, Instant};

use winc_i18n::t;

use super::{TaskAction, TaskHit, TaskRow, TaskState};
use crate::app::input::context_menu::{MenuCommand, MenuEntry, MenuTarget};
use crate::app::{App, NoticeKind};

/// 等工作树被移除最多等多久：用户在确认框里取消了，就不再看。
const REMOVE_WAIT: Duration = Duration::from_secs(10 * 60);

/// 右键菜单里的一项。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskCommand {
    Open,
    OpenWindow,
    Stop,
    Remove,
}

impl TaskCommand {
    pub(crate) fn label(self) -> &'static str {
        match self {
            TaskCommand::Open => t!("agent-task-menu-open"),
            TaskCommand::OpenWindow => t!("agent-task-menu-open-window"),
            TaskCommand::Stop => t!("agent-task-menu-stop"),
            TaskCommand::Remove => t!("agent-task-menu-remove"),
        }
    }
}

/// 等着被移除的工作树：会话编号、目录、什么时候开始等的。
#[derive(Debug, Clone)]
pub(crate) struct Removing {
    pub id: u64,
    pub dir: PathBuf,
    pub since: Instant,
}

impl App {
    /// 右键点在「任务」视图里的一段会话上。
    pub(in crate::app) fn agent_tasks_context_target(&self, x: f32, y: f32) -> Option<MenuTarget> {
        if !self.agent_tasks_shown() {
            return None;
        }
        (self.agent.tasks.hits.iter())
            .find(|(rect, hit)| rect.contains(x, y) && matches!(hit, TaskHit::Session(_)))
            .and_then(|(_, hit)| match hit {
                TaskHit::Session(row) => Some(MenuTarget::AgentTask(row.id)),
                _ => None,
            })
    }

    /// 总览里会话 `id` 的那一行。
    fn agent_task_by_id(&self, id: u64) -> Option<TaskRow> {
        let hub = self.link.shared.agents.borrow();
        (hub.overview().sessions.iter())
            .find(|r| r.id == id)
            .cloned()
    }

    /// 会话 `id` 的右键菜单。
    pub(in crate::app) fn agent_task_menu(&self, id: u64) -> Vec<MenuEntry> {
        let Some(row) = self.agent_task_by_id(id) else {
            return Vec::new();
        };
        let item = |command, on| MenuEntry::Item(MenuCommand::AgentTask(command), on);
        let here = row.window.is_some() && row.window == self.link.key;
        let busy = matches!(row.state, TaskState::Running | TaskState::Asking);
        let mut menu = vec![
            item(TaskCommand::Open, true),
            item(TaskCommand::OpenWindow, !here),
            item(TaskCommand::Stop, busy),
        ];
        if row.branch.is_some() {
            menu.push(MenuEntry::Separator);
            menu.push(item(TaskCommand::Remove, row.state != TaskState::Preparing));
        }
        menu
    }

    /// 执行会话 `id` 的右键菜单里的一项。
    pub(in crate::app) fn run_agent_task_menu(&mut self, command: MenuCommand, id: u64) {
        let MenuCommand::AgentTask(command) = command else {
            return;
        };
        let Some(row) = self.agent_task_by_id(id) else {
            return;
        };
        match command {
            TaskCommand::Open => self.open_agent_task(&row),
            TaskCommand::OpenWindow => {
                let action = TaskAction::Show {
                    id,
                    dir: row.dir.clone(),
                };
                self.link.shared.agents.borrow_mut().push_action(action);
                let request = crate::winc::Request::NewWindow(Some(row.dir.clone()));
                self.link.shared.request(request);
            }
            TaskCommand::Stop => {
                if self.agent.chat.id == id {
                    self.stop_agent();
                } else {
                    let action = TaskAction::Stop { id };
                    self.link.shared.agents.borrow_mut().push_action(action);
                }
            }
            TaskCommand::Remove => self.remove_agent_task(&row),
        }
        self.request_redraw();
    }

    /// 移除工作树任务 `row`（见本模块）。
    fn remove_agent_task(&mut self, row: &TaskRow) {
        if matches!(row.state, TaskState::Running | TaskState::Asking) {
            self.notify(NoticeKind::Warning, t!("agent-task-stop-first"));
            return;
        }
        let worktree = (self.git.worktrees.iter()).position(|w| same_dir(&w.path, &row.dir));
        let Some(i) = worktree else {
            let name = winc_editor::display_name(&row.dir).into_owned();
            self.notify(
                NoticeKind::Warning,
                t!("agent-task-remove-elsewhere", name = name),
            );
            return;
        };
        // 先结束 Agent 的进程：它的工作目录在工作树里。
        if self.agent.chat.id == row.id {
            self.stop_agent_session();
        } else {
            let action = TaskAction::Release { id: row.id };
            self.link.shared.agents.borrow_mut().push_action(action);
        }
        self.link
            .shared
            .agents
            .borrow_mut()
            .removing
            .push(Removing {
                id: row.id,
                dir: row.dir.clone(),
                since: Instant::now(),
            });
        self.remove_worktree(i);
    }

    /// 本窗口的会话的工作树已经移除：换成本目录的一段新会话，原来的不要了。返回是否是它。
    pub(crate) fn drop_agent_task(&mut self, id: u64) -> bool {
        if self.agent.chat.id != id {
            return false;
        }
        let mut next = self.agent.chat.fresh();
        next.dir = self.agent_cwd();
        let old = std::mem::replace(&mut self.agent.chat, next);
        self.agent.view.replace_draft(None);
        archive(old);
        self.request_redraw();
        true
    }
}

/// 会话的工作树没了：结束进程，删掉记录。
pub(crate) fn archive(mut session: crate::app::agent::chat::Session) {
    if session.chat.is_some() {
        session.stop();
    }
    if let Some(id) = &session.session {
        crate::app::agent::chat::forget(session.backend, id);
    }
}

/// 两个目录是同一个（大小写、分隔符不同也算）。
fn same_dir(a: &std::path::Path, b: &std::path::Path) -> bool {
    winc_editor::same_folder(a, b)
}

impl super::super::hub::AgentHub {
    /// 等着被移除、目录已经没了的工作树任务的会话编号；等太久的不再等。
    #[allow(
        clippy::disallowed_methods,
        reason = "只用于本机目录：远端仓库不能建工作树任务"
    )]
    pub(crate) fn take_removed(&mut self) -> Vec<u64> {
        let now = Instant::now();
        self.removing
            .retain(|r| now.saturating_duration_since(r.since) < REMOVE_WAIT);
        let (gone, left): (Vec<Removing>, Vec<Removing>) = std::mem::take(&mut self.removing)
            .into_iter()
            .partition(|r| !r.dir.exists());
        self.removing = left;
        gone.into_iter().map(|r| r.id).collect()
    }

    /// 停放着的会话 `id` 的工作树没了：去掉它。
    pub(crate) fn drop_task(&mut self, id: u64) {
        if let Some(at) = self.parked.iter().position(|s| s.id == id) {
            archive(self.parked.remove(at));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::agent::hub::tests::opened;
    use crate::app::agent::tasks::TaskInfo;
    use crate::winc::Winc;

    fn commands(menu: &[MenuEntry]) -> Vec<(TaskCommand, bool)> {
        (menu.iter())
            .filter_map(|e| match e {
                MenuEntry::Item(MenuCommand::AgentTask(c), on) => Some((*c, *on)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn only_worktree_tasks_can_be_removed_and_only_busy_ones_stopped() {
        let dir = tempfile::tempdir().unwrap();
        let mut winc = Winc::new(None, None);
        let a = winc.add_detached(opened(dir.path()));
        winc.app(a).sync_agent_folder();
        winc.app(a)
            .agent
            .chat
            .push_for_test(crate::app::agent::chat::EntryKind::User, "问");
        let id = winc.app(a).agent.chat.id;
        winc.settle_for_test();
        let menu = commands(&winc.app(a).agent_task_menu(id));
        assert_eq!(
            menu,
            [
                (TaskCommand::Open, true),
                (TaskCommand::OpenWindow, false),
                (TaskCommand::Stop, false)
            ]
        );
        winc.app(a).agent.chat.task = Some(TaskInfo {
            repo: dir.path().to_path_buf(),
            branch: "agent/x".into(),
            base: "dev".into(),
        });
        winc.app(a)
            .agent
            .chat
            .apply(winc_agent::chat::Event::TurnStarted);
        winc.settle_for_test();
        let menu = commands(&winc.app(a).agent_task_menu(id));
        assert_eq!(menu[2], (TaskCommand::Stop, true));
        assert_eq!(menu[3], (TaskCommand::Remove, true));
        // 还在回答：先要停下。
        let row = winc.app(a).agent_task_by_id(id).unwrap();
        winc.app(a).remove_agent_task(&row);
        assert!(winc.app(a).link.shared.agents.borrow().removing.is_empty());
    }

    #[test]
    fn a_task_whose_worktree_is_gone_is_dropped_wherever_it_is() {
        let one = tempfile::tempdir().unwrap();
        let (here, parked) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let mut winc = Winc::new(None, None);
        let a = winc.add_detached(opened(one.path()));
        winc.app(a).sync_agent_folder();
        // 本窗口一段，停放一段，都是工作树任务。
        let app = winc.app(a);
        app.agent
            .chat
            .push_for_test(crate::app::agent::chat::EntryKind::User, "停放的");
        app.agent.chat.dir = parked.path().to_path_buf();
        let parked_id = app.agent.chat.id;
        let mut next = app.agent.chat.fresh();
        next.dir = here.path().to_path_buf();
        app.show_agent_session(next);
        app.agent
            .chat
            .push_for_test(crate::app::agent::chat::EntryKind::User, "这里的");
        let here_id = app.agent.chat.id;
        {
            let mut hub = app.link.shared.agents.borrow_mut();
            for (id, dir) in [(here_id, here.path()), (parked_id, parked.path())] {
                let since = Instant::now();
                hub.removing.push(Removing {
                    id,
                    dir: dir.to_path_buf(),
                    since,
                });
            }
        }
        winc.settle_for_test();
        assert_eq!(winc.app(a).agent.chat.id, here_id, "目录还在：不动");

        let (here_path, parked_path) = (here.path().to_path_buf(), parked.path().to_path_buf());
        drop((here, parked));
        assert!(!here_path.exists() && !parked_path.exists());
        winc.settle_for_test();
        let app = winc.app(a);
        assert_ne!(app.agent.chat.id, here_id, "本窗口换成了新的一段");
        assert!(app.agent.chat.entries.is_empty());
        let hub = app.link.shared.agents.borrow();
        assert!(hub.removing.is_empty());
        assert!(
            hub.overview()
                .sessions
                .iter()
                .all(|r| r.id != parked_id && r.id != here_id)
        );
    }
}
