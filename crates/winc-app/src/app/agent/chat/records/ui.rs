//! 只有记录的会话在窗口里的菜单、打开、改名和移除，以及在后台读记录。

use crate::app::agent::chat::saved::{self, Record};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::Instant;

use alula_agent::chat::{Backend, SessionInfo};
use winc_i18n::t;

use super::{SessionTarget, find_projects};
use crate::app::agent::AgentEvent;
use crate::app::agent::chat::Session;
use crate::app::agent::chat::lead::{AgentIntegrateTarget, Worker, integration_menu};
use crate::app::agent::hub::Integration;
use crate::app::agent::tasks::{Page, TaskAction};
use crate::app::input::context_menu::{MenuCommand, MenuEntry, MenuTarget};
use crate::app::{App, NoticeKind, UserEvent};

/// 只有记录的会话的右键菜单里的一项。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionCommand {
    /// 打开会话开过的 PR：只有一个时为 `None`，否则是第几个。
    Pull(Option<usize>),
    /// 打开「PR」卡片，见 `agent::pulls`；参数是会话已经开过 PR。
    PullPanel(bool),
    Open,
    OpenWindow,
    Reveal,
    Terminal,
    Fork,
    /// 换 Agent 继续、存成交接文件。
    Pass(crate::app::agent::chat::pass::Pass),
    CopyId,
    Pin(bool),
    Unread(bool),
    Archive(bool),
    Rename,
    Delete,
    /// 对话里的提问用的，见 `rewind`：从它之前分叉、回退到它之前。
    ForkHere,
    Revert,
}

impl SessionCommand {
    pub(crate) fn label(self) -> &'static str {
        match self {
            SessionCommand::Pull(_) => t!("agent-pull-open"),
            SessionCommand::PullPanel(false) => t!("agent-pull-new"),
            SessionCommand::PullPanel(true) => t!("agent-pull-look"),
            SessionCommand::OpenWindow => t!("workspace-open-folder-new-window"),
            SessionCommand::Reveal => crate::system::reveal_label(),
            SessionCommand::Terminal => t!("settings-page-terminal"),
            SessionCommand::Fork => t!("agent-session-fork"),
            SessionCommand::Pass(pass) => pass.label(),
            SessionCommand::ForkHere => t!("agent-chat-fork-here"),
            SessionCommand::Revert => t!("agent-chat-revert"),
            SessionCommand::CopyId => t!("agent-session-copy-id"),
            SessionCommand::Pin(true) => t!("agent-session-pin"),
            SessionCommand::Pin(false) => t!("agent-session-unpin"),
            SessionCommand::Unread(true) => t!("agent-session-unread"),
            SessionCommand::Unread(false) => t!("agent-session-read"),
            SessionCommand::Archive(true) => t!("agent-session-archive"),
            SessionCommand::Archive(false) => t!("agent-session-unarchive"),
            SessionCommand::Open => t!("agent-task-menu-open"),
            SessionCommand::Rename => t!("agent-task-menu-rename"),
            SessionCommand::Delete => t!("agent-session-delete"),
        }
    }
}

/// 两种会话共用目录操作，实时会话的新窗口还要交接进程。
pub(crate) fn open_in(window: MenuEntry) -> MenuEntry {
    let item = |c| MenuEntry::Item(MenuCommand::AgentSession(c), true);
    MenuEntry::Submenu(
        t!("agent-session-open-in").to_owned(),
        vec![
            window,
            item(SessionCommand::Reveal),
            item(SessionCommand::Terminal),
        ],
    )
}

impl App {
    pub(in crate::app::agent) fn session_dir_exists(&mut self, dir: &Path) -> bool {
        if winc_backend::fs::is_dir(dir) {
            return true;
        }
        let name = winc_editor::display_name(dir).into_owned();
        self.notify(
            NoticeKind::Warning,
            t!("agent-sessions-dir-gone", name = name),
        );
        false
    }

    pub(in crate::app::agent) fn session_directory_action(
        &mut self,
        command: SessionCommand,
        dir: &Path,
    ) {
        if !self.session_dir_exists(dir) {
            return;
        }
        match command {
            SessionCommand::Reveal => self.reveal_in_file_manager(dir),
            SessionCommand::Terminal => self.open_in_terminal(Some(dir)),
            _ => {}
        }
    }

    pub(in crate::app::agent) fn copy_session_id(&mut self, id: String) {
        self.set_clipboard(id, false);
        self.flash(t!("agent-session-id-copied"));
    }

    /// 记录变过时重新读；换了目录时收起各 Agent 自己的记录。
    pub(crate) fn refresh_agent_records(&mut self) {
        self.start_session_archive();
        let dir = self.agent_cwd();
        let records = &mut self.agent.tasks.records;
        records.refresh_list();
        records.enter(dir);
        self.look_up_agent_projects();
        self.scan_workspaces();
    }

    /// 在后台查还没查过的目录属于哪个仓库：目录可能在网络盘或远端，不能在界面线程上查。
    fn look_up_agent_projects(&mut self) {
        let Some(proxy) = self.link.proxy.clone() else {
            return;
        };
        let cwd = self.agent_cwd();
        let records = &mut self.agent.tasks.records;
        let hub = self.link.shared.agents.borrow();
        let new = records.new_dirs(&cwd, hub.overview());
        if new.is_empty() {
            return;
        }
        winc_editor::background::spawn_blocking(move || {
            let found = find_projects(new);
            let _ = proxy.send_event(UserEvent::Agent(AgentEvent::ProjectsFound(found)));
        });
    }

    /// 各目录所属的项目查到了。
    pub(crate) fn agent_projects_found(&mut self, found: Vec<(String, Option<PathBuf>)>) {
        self.agent.tasks.records.projects_found(found);
        self.request_redraw();
    }

    pub(in crate::app::agent) fn open_cli_sessions(&mut self) {
        self.find_agent_sessions();
        self.refresh_agent_records();
        self.reset_session_page();
        self.agent.tasks.page = Page::Cli;
        self.agent.tasks.records.clear_own();
        for backend in Backend::ALL {
            self.read_agent_own(backend);
        }
    }

    fn read_agent_own(&mut self, backend: Backend) {
        let program = self.agent_program(backend);
        self.request_redraw();
        let dir = self.agent.tasks.records.read_own(backend);
        if let Some(proxy) = self.link.proxy.clone() {
            winc_editor::background::spawn_blocking(move || {
                let list = alula_agent::sessions::list(backend, &dir, program.as_deref())
                    .map_err(|e| e.kind());
                let _ = proxy.send_event(UserEvent::Agent(AgentEvent::SessionsListed(
                    backend, dir, list,
                )));
            });
        }
    }

    /// 目录 `dir` 下 `backend` 自己的会话读到了；换了目录的不要。
    pub(crate) fn agent_sessions_listed(
        &mut self,
        backend: Backend,
        dir: &Path,
        list: Result<Vec<SessionInfo>, ErrorKind>,
    ) {
        if (self.agent.tasks.records).own_listed(backend, dir, list) {
            self.request_redraw();
        }
    }

    /// 正在永久删除的会话不能再续，说一声。
    fn session_deleting(&mut self, record: &Record) -> bool {
        let hub = self.link.shared.agents.borrow();
        let deleting = hub.deleting(record.backend, &record.session);
        drop(hub);
        if deleting {
            self.flash(t!("agent-session-deleting"));
        }
        deleting
    }

    /// 续上 `record`：别的窗口正在看时到那里去；是本窗口的目录时在这里，否则交给开着那个目录的窗口，没有时新开一个。
    pub(in crate::app::agent) fn open_saved_session(&mut self, record: &Record) {
        if self.session_deleting(record) {
            return;
        }
        if let Some(row) = self.shown_elsewhere(record) {
            self.open_agent_task(&row);
            return;
        }
        let dir = PathBuf::from(&record.dir);
        if winc_editor::same_folder(&dir, &self.agent_cwd()) {
            self.resume_agent_record(record);
            return;
        }
        if !self.session_dir_exists(&dir) {
            return;
        }
        let action = TaskAction::Resume {
            record: Box::new(record.clone()),
            since: Instant::now(),
        };
        self.link.shared.agents.borrow_mut().push_action(action);
        let request = crate::winc::Request::NewWindow(Some(dir));
        self.link.shared.request(request);
    }

    /// 在本窗口续上 `record`，打开聊天。
    pub(crate) fn resume_agent_record(&mut self, record: &Record) {
        if self.session_deleting(record) {
            return;
        }
        self.sync_agent_folder();
        self.load_agent_saved();
        if self.agent.tasks.page == Page::Cli {
            saved::import(record);
            self.reset_session_page();
        }
        self.open_agent_record(record);
        self.open_agent_chat();
    }

    /// 记录里的会话 `target`。
    pub(in crate::app) fn saved_session(&self, target: &SessionTarget) -> Option<&Record> {
        self.agent.tasks.records.find(target)
    }

    /// 还没拿到 Codex 编号的任务只有指挥会话这一份记录。
    pub(in crate::app::agent) fn can_remove_record(&self, record: &Record) -> bool {
        (self.link.shared.agents.borrow()).can_remove_record(record)
    }

    /// 只有记录的会话的右键菜单。
    pub(in crate::app) fn agent_session_context_menu(
        &self,
        target: &SessionTarget,
    ) -> Vec<MenuEntry> {
        let Some(r) = self.saved_session(target) else {
            return Vec::new();
        };
        let hub = self.link.shared.agents.borrow();
        if hub.deleting(r.backend, &r.session) {
            return Vec::new();
        }
        let item = |c| MenuEntry::Item(MenuCommand::AgentSession(c), true);
        use SessionCommand::*;
        let away = !winc_editor::same_folder(Path::new(&r.dir), &self.agent_cwd());
        let window = MenuEntry::Item(MenuCommand::AgentSession(OpenWindow), away);
        let mut menu = crate::app::agent::tasks::pull_menu(&r.pulls, r.worker.is_none());
        menu.extend([item(Open), open_in(window), MenuEntry::Separator]);
        // 归档后不能再收藏，已经收藏的仍能取消。
        if !r.archived || r.pinned {
            menu.push(item(Pin(!r.pinned)));
        }
        if !r.archived {
            menu.push(item(Unread(!r.unread)));
        }
        menu.extend([item(Rename), MenuEntry::Separator, item(Fork)]);
        menu.extend(self.record_pass_menu(r, |p| item(Pass(p))));
        menu.extend([
            item(CopyId),
            MenuEntry::Separator,
            item(Archive(!r.archived)),
        ]);
        if let Some(w) = r.worker.as_deref() {
            let live = hub.overview().sessions.iter().any(|row| row.matches(r));
            menu.extend(integration_menu(w, !live));
            if w.tree_root().is_some() {
                menu.push(MenuEntry::Item(
                    MenuCommand::AgentTask(crate::app::agent::tasks::TaskCommand::Remove),
                    !w.running && self.can_remove_record(r),
                ));
                return menu;
            }
        }
        menu.push(MenuEntry::Item(
            MenuCommand::AgentSession(Delete),
            self.can_delete_session(&target.into()),
        ));
        menu
    }

    /// 从记录里还原执行者 `worker`；对不上时为 `None`。
    fn saved_worker(&self, worker: &Worker) -> Option<Session> {
        let chat = self.agent.chat.get();
        chat.saved_worker(&worker.lead, worker.id).ok()
    }

    /// 执行只有记录的会话的右键菜单。
    pub(in crate::app) fn run_agent_session_menu(
        &mut self,
        command: MenuCommand,
        target: SessionTarget,
    ) {
        let Some(record) = self.saved_session(&target).cloned() else {
            return;
        };
        let MenuCommand::AgentSession(command) = command else {
            use crate::app::agent::tasks::TaskCommand;
            if let MenuCommand::AgentTask(
                action @ (TaskCommand::Integrate | TaskCommand::Cleanup | TaskCommand::Remove),
            ) = command
                && let Some(w) = record.worker.as_ref()
                && !self
                    .link
                    .shared
                    .agents
                    .borrow()
                    .overview()
                    .sessions
                    .iter()
                    .any(|row| row.matches(&record))
                && let Some(s) = self.saved_worker(w)
                && s.record_id() == Some(record.session.as_str())
            {
                let row = s.row(None);
                let already_live = self
                    .link
                    .shared
                    .agents
                    .borrow()
                    .parked()
                    .any(|p| p.backend == s.backend && p.record_id() == s.record_id());
                if already_live {
                    return;
                }
                if action == TaskCommand::Integrate
                    && let Some(consent) = s.links.worker.as_ref().and_then(|w| w.consent())
                {
                    self.confirm_markerless(AgentIntegrateTarget::Saved(target.clone()), consent);
                    return;
                }
                if action == TaskCommand::Remove {
                    // 只有记录，没有进程：工作树没了以后记录跟着去掉，取消时什么都不变。
                    if row.worker.as_ref().is_some_and(|w| w.tree_root().is_some()) {
                        self.remove_agent_task(&row);
                    }
                } else {
                    let mut hub = self.link.shared.agents.borrow_mut();
                    hub.hold(s);
                    hub.integrations.push(Integration {
                        id: row.id,
                        cleanup: action == TaskCommand::Cleanup,
                        consent: None,
                    });
                }
            }
            self.request_redraw();
            return;
        };
        match command {
            SessionCommand::Pull(which) => {
                self.open_menu_pull(&MenuTarget::AgentSession(target), which);
            }
            SessionCommand::PullPanel(_) => self.open_record_pulls(&record),
            SessionCommand::Open | SessionCommand::OpenWindow => self.open_saved_session(&record),
            SessionCommand::Fork => self.fork_record(&record),
            SessionCommand::Pass(pass) => self.pass_record(&record, pass),
            // 只在对话的菜单里。
            SessionCommand::ForkHere | SessionCommand::Revert => {}
            SessionCommand::CopyId => self.copy_session_id(record.session),
            SessionCommand::Reveal | SessionCommand::Terminal => {
                self.session_directory_action(command, Path::new(&record.dir))
            }
            SessionCommand::Pin(on) => {
                saved::edit(target.backend, &target.session, |r| r.set_pinned(on));
            }
            SessionCommand::Unread(on) => {
                saved::edit(target.backend, &target.session, |r| r.set_unread(on));
            }
            SessionCommand::Archive(on) => {
                saved::edit(target.backend, &target.session, |r| r.set_archived(on));
                self.sync_archive(target.backend, &target.session, on);
            }
            SessionCommand::Rename => {
                let mut field = crate::app::TextField::default();
                field.set_text(record.name.as_deref().unwrap_or(&record.title));
                self.show_form_dialog(
                    crate::app::git::form::FormKind::RenameSession(target.backend, target.session),
                    field,
                    winc_layout::DialogPart::Branch,
                );
            }
            SessionCommand::Delete => {
                let title = record.name.as_deref().unwrap_or(&record.title);
                self.ask_delete_session((&target).into(), title, record.task.is_some());
            }
        }
        self.request_redraw();
    }

    /// 只有记录的会话改名为 `name`；空的是改回第一个问题。
    pub(in crate::app) fn rename_agent_record(&mut self, backend: Backend, id: &str, name: &str) {
        let target = SessionTarget {
            backend,
            session: id.to_owned(),
        };
        let title = self.saved_session(&target).map(|r| r.title.as_str());
        let mut hub = self.link.shared.agents.borrow_mut();
        hub.rename_record(backend, id, name, title);
        drop(hub);
        self.request_redraw();
    }
}
