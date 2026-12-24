//! 「会话」视图里开着的会话的右键菜单。
//! 只有记录的会话的菜单见 `chat::records`。
//!
//! 比较（只对工作树任务）用 Git 日志的分支比较，它只看自己窗口的仓库，所以先打开工作树的窗口，等
//! 那里的 Git 状态读好了再比。它只比较已提交的内容，有没提交的改动时说一声。并行任务没有基准分支，
//! 和建任务时的基准快照比，没提交的改动也算（`git_compare_snapshot`）。
//!
//! 删除会话见 `delete`，工作树和分支留着。
//!
//! 移除工作树任务：会话在回答或等你处理时先要停下。然后结束 Agent 的进程（它的工作
//! 目录在工作树里，Windows 上占着目录就移不走），走位置选择器「移除工作树」的同一套流程：工作树在
//! 别的窗口开着时先请用户关掉，检查没提交的改动和没合并的提交，确认后目录移到废纸篓。工作树没了
//! 以后，会话从总览里去掉、记录删掉，不能再续（`Winc::settle_agents` 每次看一眼目录还在不在）。

use std::path::PathBuf;
use std::time::{Duration, Instant};

use winc_i18n::t;

use super::{DeleteTarget, Line, TaskAction, TaskHit, TaskRow, TaskState};
use crate::app::agent::chat::{
    pass::Pass,
    records::{SessionCommand, SessionTarget, open_in},
    saved,
};
use crate::app::agent::hub::Integration;
use crate::app::input::context_menu::{MenuCommand, MenuEntry, MenuTarget};
use crate::app::{App, NoticeKind};

/// 等工作树被移除最多等多久：用户在确认框里取消了，就不再看。
const REMOVE_WAIT: Duration = Duration::from_secs(10 * 60);

/// 等工作树的窗口打开、读好 Git 状态最多等多久。
pub(crate) const COMPARE_WAIT: Duration = Duration::from_secs(30);

/// 右键菜单里的一项。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskCommand {
    Open,
    OpenWindow,
    Fork,
    /// 换 Agent 继续、存成交接文件。
    Pass(Pass),
    CopyId,
    Pin(bool),
    Unread(bool),
    Archive,
    Rename,
    Integrate,
    Cleanup,
    Stop,
    Compare,
    /// 并行任务：和基准快照比较。
    CompareSnapshot,
    /// 连同工作树一起移除。
    Remove,
    /// 删除这段会话，见 `delete`。
    Delete,
}

impl TaskCommand {
    pub(crate) fn label(self) -> &'static str {
        match self {
            TaskCommand::Pin(on) => SessionCommand::Pin(on).label(),
            TaskCommand::Unread(on) => SessionCommand::Unread(on).label(),
            TaskCommand::Archive => SessionCommand::Archive(true).label(),
            TaskCommand::Open => t!("agent-task-menu-open"),
            TaskCommand::OpenWindow => SessionCommand::OpenWindow.label(),
            TaskCommand::Fork => SessionCommand::Fork.label(),
            TaskCommand::Pass(pass) => pass.label(),
            TaskCommand::CopyId => SessionCommand::CopyId.label(),
            TaskCommand::Rename => t!("agent-task-menu-rename"),
            TaskCommand::Integrate => t!("agent-task-integrate"),
            TaskCommand::Cleanup => t!("agent-task-cleanup"),
            TaskCommand::Stop => t!("agent-task-menu-stop"),
            TaskCommand::Compare => t!("agent-task-menu-compare"),
            TaskCommand::CompareSnapshot => t!("agent-task-menu-compare-snapshot"),
            TaskCommand::Remove => t!("agent-task-menu-remove"),
            TaskCommand::Delete => SessionCommand::Delete.label(),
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

impl TaskRow {
    /// 工作树任务用哪一项比较、和什么比；没有可比的为 `None`。
    fn comparison(&self) -> (TaskCommand, Option<&str>) {
        let base = self.base.as_deref();
        if self
            .worker
            .as_ref()
            .is_some_and(|w| w.tree_root().is_some())
        {
            // 老记录没有存基准。
            let base = base.filter(|b| winc_editor::git::is_commit_hash(b));
            (TaskCommand::CompareSnapshot, base)
        } else {
            // 从分离的提交建的没有可比的分支。
            (TaskCommand::Compare, base.filter(|b| *b != "HEAD"))
        }
    }
}

impl From<&TaskRow> for DeleteTarget {
    fn from(row: &TaskRow) -> Self {
        Self {
            id: Some(row.id),
            backend: row.backend,
            session: row.session.clone(),
        }
    }
}

impl App {
    /// 右键点在「会话」视图里的一段会话上；标题、终端和 Agent 自己的记录没有菜单。
    pub(in crate::app) fn agent_tasks_context_target(&self, x: f32, y: f32) -> Option<MenuTarget> {
        if !self.agent_tasks_shown() {
            return None;
        }
        let line = (self.agent.tasks.hits.iter()).find_map(|(rect, hit)| match hit {
            TaskHit::Line(line) if rect.contains(x, y) => Some(line),
            _ => None,
        })?;
        match line {
            Line::Live(live) => {
                let id = live.row.id;
                (self.agent_task_by_id(id)).map(|_| MenuTarget::AgentTask(id))
            }
            Line::Saved(saved) => {
                let target = SessionTarget {
                    backend: saved.record.backend,
                    session: saved.record.session.clone(),
                };
                let known = !self.agent_session_context_menu(&target).is_empty();
                known.then_some(MenuTarget::AgentSession(target))
            }
            _ => None,
        }
    }

    /// 总览里会话 `id` 的那一行。
    pub(in crate::app) fn agent_task_by_id(&self, id: u64) -> Option<TaskRow> {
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
        let busy = matches!(row.state, TaskState::Running | TaskState::Asking)
            || row.worker.as_ref().is_some_and(|w| w.running) && row.state == TaskState::Preparing;
        let mut menu = vec![
            item(TaskCommand::Open, true),
            open_in(item(TaskCommand::OpenWindow, !here)),
            MenuEntry::Separator,
        ];
        let record = self
            .agent
            .tasks
            .records
            .list
            .iter()
            .find(|r| row.matches(r));
        if let Some(r) = record {
            menu.push(item(TaskCommand::Pin(!r.pinned), true));
        }
        if row.window.is_none() && !busy && row.state != TaskState::Preparing {
            let unread = row.state == TaskState::Done || record.is_some_and(|r| r.unread);
            menu.push(item(TaskCommand::Unread(!unread), true));
        }
        menu.extend([item(TaskCommand::Rename, true), MenuEntry::Separator]);
        if row.session.is_some() {
            menu.push(item(TaskCommand::Fork, row.can_fork()));
            menu.extend(self.task_pass_menu(&row, |p| item(TaskCommand::Pass(p), true)));
            menu.extend([item(TaskCommand::CopyId, true), MenuEntry::Separator]);
        }
        if !row.integrating {
            menu.push(item(TaskCommand::Stop, busy));
        }
        if let Some(w) = row.worker.as_deref() {
            menu.extend(w.integration_menu(row.integration_idle));
        }
        if row.branch.is_some() {
            let (command, base) = row.comparison();
            let made = row.state != TaskState::Preparing;
            menu.push(item(command, base.is_some() && made));
        }
        menu.push(MenuEntry::Separator);
        if record.is_some() {
            menu.push(item(TaskCommand::Archive, self.can_archive(&row)));
        }
        if row.branch.is_some() {
            menu.push(item(
                TaskCommand::Remove,
                !row.integrating && row.state != TaskState::Preparing,
            ));
        }
        // 执行者的工作树还在时，要连同工作树一起移除。
        if !(row.worker.as_ref()).is_some_and(|w| w.tree_root().is_some()) {
            let on = self.can_delete_session(&(&row).into());
            menu.push(item(TaskCommand::Delete, on));
        }
        menu
    }

    /// 执行会话 `id` 的右键菜单里的一项。
    pub(in crate::app) fn run_agent_task_menu(&mut self, command: MenuCommand, id: u64) {
        let Some(row) = self.agent_task_by_id(id) else {
            return;
        };
        let MenuCommand::AgentTask(command) = command else {
            if let MenuCommand::AgentSession(action) = command {
                self.session_directory_action(action, &row.dir);
            }
            return;
        };
        match command {
            TaskCommand::Integrate => self.agent_integrate_menu(id),
            TaskCommand::Cleanup => {
                self.link
                    .shared
                    .agents
                    .borrow_mut()
                    .integrations
                    .push(Integration {
                        id,
                        cleanup: true,
                        consent: None,
                    })
            }
            TaskCommand::Stop | TaskCommand::Remove if row.integrating => return,
            TaskCommand::Fork => self.fork_task(&row),
            TaskCommand::Pass(pass) => self.pass_task(&row, pass),
            TaskCommand::CopyId => {
                if let Some(id) = row.session {
                    self.copy_session_id(id);
                }
            }
            TaskCommand::Archive => self.archive_task(&row),
            TaskCommand::Pin(on) => {
                if let Some(id) = &row.session {
                    saved::edit(row.backend, id, |r| r.set_pinned(on));
                }
            }
            TaskCommand::Unread(on) => {
                let mut hub = self.link.shared.agents.borrow_mut();
                hub.with_parked(id, |s| {
                    if s.active() || s.task_state() == TaskState::Preparing {
                        return;
                    }
                    // 有记录时未读点跟着记录走，答完没看的标记仍由窗口管理。
                    s.unseen = None;
                    if let Some(id) = s.record_id()
                        && saved::edit(s.backend, id, |r| r.set_unread(on))
                    {
                        return;
                    }
                    s.unseen = on.then_some(false);
                });
            }
            TaskCommand::Open => self.open_agent_task(&row),
            TaskCommand::OpenWindow => {
                if !self.session_dir_exists(&row.dir) {
                    return;
                }
                let action = TaskAction::Show {
                    id,
                    dir: row.dir.clone(),
                };
                self.link.shared.agents.borrow_mut().push_action(action);
                let request = crate::winc::Request::NewWindow(Some(row.dir.clone()));
                self.link.shared.request(request);
            }
            TaskCommand::Rename => self.ask_rename_task(id),
            TaskCommand::Compare | TaskCommand::CompareSnapshot => {
                if let (now, Some(base)) = row.comparison()
                    && now == command
                {
                    let snapshot = now == TaskCommand::CompareSnapshot;
                    self.ask_compare_task(row.dir.clone(), base.to_owned(), snapshot);
                }
            }
            TaskCommand::Stop => {
                if self.agent.chat.id == id {
                    self.stop_agent();
                } else {
                    let action = TaskAction::Stop { id };
                    self.link.shared.agents.borrow_mut().push_action(action);
                }
            }
            TaskCommand::Remove => {
                self.remove_agent_task(&row);
            }
            TaskCommand::Delete => {
                self.ask_delete_session((&row).into(), &row.title, row.branch.is_some());
            }
        }
        self.request_redraw();
    }

    /// 和基准分支（`snapshot` 时是基准快照的提交号）`base` 比较工作树 `dir`：不在本窗口时先打开
    /// 它的窗口。
    fn ask_compare_task(&mut self, dir: PathBuf, base: String, snapshot: bool) {
        if self.can_compare_agent_task(&dir) {
            self.compare_agent_task(base, snapshot);
            return;
        }
        let action = TaskAction::Compare {
            dir: dir.clone(),
            base,
            snapshot,
            since: Instant::now(),
        };
        self.link.shared.agents.borrow_mut().push_action(action);
        let request = crate::winc::Request::NewWindow(Some(dir));
        self.link.shared.request(request);
    }

    /// 本窗口开着工作树 `dir`，Git 状态也读好了。
    pub(crate) fn can_compare_agent_task(&self, dir: &std::path::Path) -> bool {
        self.shows_agent_dir(dir) && self.git.status.is_some()
    }

    /// 在本窗口比较当前分支和 `base`；`snapshot` 时比较工作树和基准快照。
    pub(crate) fn compare_agent_task(&mut self, base: String, snapshot: bool) {
        if snapshot {
            self.git_compare_snapshot(base);
            self.request_redraw();
            return;
        }
        let dirty = self.agent_task_dirty();
        self.git_compare_branch(format!("refs/heads/{base}"), base, false);
        if dirty {
            self.flash(t!("agent-task-compare-dirty"));
        }
        self.request_redraw();
    }

    /// 打开会话 `id` 的重命名对话框。
    pub(in crate::app::agent) fn ask_rename_task(&mut self, id: u64) {
        let name = if self.agent.chat.id == id {
            self.agent.chat.name.clone()
        } else {
            self.agent_task_by_id(id).map(|row| row.title)
        };
        let mut field = crate::app::TextField::default();
        field.set_text(name.as_deref().unwrap_or_default());
        self.show_form_dialog(
            crate::app::git::form::FormKind::RenameTask(id),
            field,
            winc_layout::DialogPart::Branch,
        );
    }

    /// 会话 `id` 改名为 `name`；空的是改回第一个问题。
    pub(in crate::app) fn rename_agent_task(&mut self, id: u64, name: String) {
        if self.agent.chat.id == id {
            self.agent.chat.rename(&name);
            self.request_redraw();
            return;
        }
        let action = TaskAction::Rename { id, name };
        self.link.shared.agents.borrow_mut().push_action(action);
    }

    /// 移除工作树任务 `row`，返回是否已发起移除。
    pub(in crate::app::agent) fn remove_agent_task(&mut self, row: &TaskRow) -> bool {
        if row.integrating || row.worker.as_ref().is_some_and(|w| w.cleanup.is_some()) {
            return false;
        }
        let root = row
            .worker
            .as_ref()
            .and_then(|w| w.tree_root())
            .unwrap_or(&row.dir);
        let worktree = (self.git.worktrees.iter()).position(|w| same_dir(&w.path, root));
        let Some(i) = worktree else {
            let name = winc_editor::display_name(&row.dir).into_owned();
            self.notify(
                NoticeKind::Warning,
                t!("agent-task-remove-elsewhere", name = name),
            );
            return false;
        };
        if self.git.worktrees[i].locked {
            self.notify(NoticeKind::Warning, t!("agent-task-remove-locked"));
            return false;
        }
        if i == 0 || self.git.current_worktree() == Some(i) {
            self.notify(NoticeKind::Warning, t!("agent-task-remove-main"));
            return false;
        }
        let mut related = vec![row.clone()];
        related.extend(
            self.link
                .shared
                .agents
                .borrow()
                .overview()
                .sessions
                .iter()
                .filter(|s| s.id != row.id && same_dir(&s.dir, &row.dir))
                .cloned(),
        );
        if related.iter().any(|r| {
            matches!(
                r.state,
                TaskState::Running | TaskState::Asking | TaskState::Preparing
            )
        }) {
            self.notify(NoticeKind::Warning, t!("agent-task-stop-first"));
            return false;
        }
        // 先结束 Agent 的进程：它的工作目录在工作树里。
        for row in related {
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
                    dir: root.to_owned(),
                    since: Instant::now(),
                });
        }
        self.agent.tasks.removal.expect(row);
        self.remove_worktree(i);
        true
    }

    /// 本窗口的会话的工作树已经移除：换成本目录的一段新会话，原来的不要了。返回是否是它。
    pub(crate) fn drop_agent_task(&mut self, id: u64) -> bool {
        if self.agent.chat.id != id
            || self
                .agent
                .chat
                .links
                .worker
                .as_ref()
                .is_some_and(|w| w.integrated)
        {
            return false;
        }
        let mut next = self.agent.chat.fresh();
        next.dir = self.agent_cwd();
        let old = std::mem::replace(&mut self.agent.chat, next);
        self.agent.view.replace_draft(None);
        discard(old);
        self.request_redraw();
        true
    }
}

/// 会话不要了：结束进程，删掉记录。
fn discard(mut session: crate::app::agent::chat::Session) {
    if session.chat.is_some() {
        session.stop();
    }
    if let Some(id) = session.record_id() {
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
        let mut ids = Vec::new();
        for r in gone {
            saved::forget_dir(&r.dir);
            ids.push(r.id);
            ids.extend(
                self.overview
                    .sessions
                    .iter()
                    .filter(|s| same_dir(&s.dir, &r.dir))
                    .map(|s| s.id),
            );
            ids.extend(
                self.parked
                    .iter()
                    .filter(|s| same_dir(&s.dir, &r.dir))
                    .map(|s| s.id),
            );
        }
        ids.sort_unstable();
        ids.dedup();
        ids
    }

    /// 停放着的会话 `id` 不要了（例如工作树没了）：去掉它。
    pub(crate) fn drop_task(&mut self, id: u64) {
        if let Some(at) = self
            .parked
            .iter()
            .position(|s| s.id == id && !s.links.worker.as_ref().is_some_and(|w| w.integrated))
        {
            discard(self.parked.remove(at));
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
                (TaskCommand::Rename, true),
                (TaskCommand::Stop, false),
                (TaskCommand::Delete, true),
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
            .apply(alula_agent::chat::Event::TurnStarted);
        winc.settle_for_test();
        let menu = commands(&winc.app(a).agent_task_menu(id));
        assert_eq!(menu[2], (TaskCommand::Stop, true));
        assert_eq!(menu[3], (TaskCommand::Compare, true));
        assert_eq!(menu[4], (TaskCommand::Remove, true));
        // 正在回答的不能删；停下后删除只管会话，工作树另有一项。
        assert_eq!(menu[5], (TaskCommand::Delete, false));
        // 还在回答：先要停下。
        let row = winc.app(a).agent_task_by_id(id).unwrap();
        winc.app(a).remove_agent_task(&row);
        assert!(winc.app(a).link.shared.agents.borrow().removing.is_empty());
    }

    #[test]
    fn comparing_waits_for_the_window_of_the_worktree_but_not_forever() {
        let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let mut winc = Winc::new(None, None);
        let a = winc.add_detached(opened(one.path()));
        winc.app(a).sync_agent_folder();
        winc.app(a)
            .ask_compare_task(two.path().to_path_buf(), "dev".into(), false);
        winc.settle_for_test();
        let waiting = |winc: &mut Winc| winc.app(a).link.shared.agents.borrow().actions.len();
        assert_eq!(waiting(&mut winc), 1, "窗口还没开");
        if let TaskAction::Compare { since, .. } =
            &mut winc.app(a).link.shared.agents.borrow_mut().actions[0]
        {
            *since = Instant::now().checked_sub(COMPARE_WAIT).unwrap();
        }
        winc.settle_for_test();
        assert_eq!(waiting(&mut winc), 0);
    }

    #[test]
    fn a_session_is_renamed_wherever_it_is() {
        let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let mut winc = Winc::new(None, None);
        let a = winc.add_detached(opened(one.path()));
        let b = winc.add_detached(opened(two.path()));
        for key in [a, b] {
            winc.app(key).sync_agent_folder();
        }
        winc.app(a)
            .agent
            .chat
            .push_for_test(crate::app::agent::chat::EntryKind::User, "第一个问题");
        let id = winc.app(a).agent.chat.id;
        let title = |winc: &mut Winc| {
            winc.settle_for_test();
            winc.app(b).agent_task_by_id(id).unwrap().title
        };
        assert_eq!(title(&mut winc), "第一个问题");
        winc.app(b).rename_agent_task(id, " 修登录 \n".into());
        assert_eq!(title(&mut winc), "修登录");
        // 停放着也能改；空的改回第一个问题。
        winc.app(a).request_close_window();
        winc.settle_for_test();
        winc.app(b).rename_agent_task(id, "  ".into());
        assert_eq!(title(&mut winc), "第一个问题");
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
        let mut fork = app.agent.chat.fresh();
        fork.dir = here.path().to_path_buf();
        fork.push_for_test(crate::app::agent::chat::EntryKind::User, "分叉");
        let fork_id = fork.id;
        app.link.shared.agents.borrow_mut().park(fork);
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
        assert!(!hub.parked().any(|s| s.id == fork_id));
        assert!(
            hub.overview()
                .sessions
                .iter()
                .all(|r| r.id != parked_id && r.id != here_id)
        );
    }
}
