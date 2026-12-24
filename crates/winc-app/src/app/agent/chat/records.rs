//! 只有记录的会话：在这里聊过、现在没开着的，和各 Agent 自己存的（包括在命令行里聊的）。它们列在
//! 侧栏的「会话」视图里（见 `tasks::list`），这里管读出来、续上、改名和移除。
//!
//! 在这里聊过的记在 `saved` 里，文件变了才重新读。各 Agent 自己的记录要启动它的命令行或扫它的
//! 目录，所以打开命令行页才在后台去读，见 [`alula_agent::sessions`]。

use std::collections::{HashMap, HashSet};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::Instant;

use alula_agent::chat::{Backend, SessionInfo};
use winc_i18n::t;

use super::saved::{self, Record, Saved, dir_key};
use crate::app::agent::AgentEvent;
use crate::app::agent::tasks::{DeleteTarget, Page, TaskAction, list::folder_key};
use crate::app::agent::{chat::lead::AgentIntegrateTarget, hub::Integration};
use crate::app::input::context_menu::{MenuCommand, MenuEntry};
use crate::app::{App, NoticeKind, UserEvent};

/// 一个窗口里读出来的记录。
#[derive(Debug, Default)]
pub(crate) struct Records {
    /// 在这里聊过的会话，最近用过的在前。
    pub list: Vec<Record>,
    /// `list` 是记录第几次改动以后读的；`None` 时要重新读。
    read: Option<u64>,
    /// 命令行页读到的记录，属于目录 `own_dir`。
    own: Vec<(Backend, Own)>,
    own_dir: PathBuf,
    /// 会话的目录（[`folder_key`]）属于哪个项目；不在仓库里的没有。
    projects: HashMap<String, PathBuf>,
    /// 已经去查过项目的目录。
    looked_up: HashSet<String>,
}

/// 一个 Agent 自己的会话记录。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Own {
    /// 正在读。
    Loading,
    /// 读到了。
    Listed(Vec<SessionInfo>),
    /// 没读出来。
    Failed(ErrorKind),
}

impl Records {
    /// 记录版本变化后再读盘。
    pub(super) fn refresh_list(&mut self) {
        let version = saved::version();
        if self.read != Some(version) {
            self.list = Saved::load().sessions;
            self.read = Some(version);
        }
    }
    /// 下次要用时重新读：别的 Alula 进程也可能改过。
    pub(crate) fn forget_read(&mut self) {
        self.read = None;
        self.looked_up.clear();
    }

    /// 目录 `folder`（[`folder_key`]）所属的项目；不在仓库里或还没查到时为 `None`。
    pub(in crate::app::agent) fn project(&self, folder: &str) -> Option<&PathBuf> {
        self.projects.get(folder)
    }

    /// `backend` 自己的记录；没读过时为 `None`。
    pub(crate) fn own(&self, backend: Backend) -> Option<&Own> {
        self.own.iter().find(|(b, _)| *b == backend).map(|(_, o)| o)
    }

    /// 读到的 `backend` 自己的会话里，这里没有聊过的。
    pub(crate) fn own_sessions(&self, backend: Backend) -> Vec<Record> {
        let Some(Own::Listed(list)) = self.own(backend) else {
            return Vec::new();
        };
        let known = |id: &str| (self.list.iter()).any(|r| r.backend == backend && r.session == id);
        (list.iter().filter(|s| !known(&s.id)))
            .map(|s| Record {
                leads: false,
                announced: false,
                last_task: 0,
                unopened: Vec::new(),
                worker: None,
                reports: Vec::new(),
                dir: dir_key(&self.own_dir),
                backend,
                session: s.id.clone(),
                title: s.title.clone(),
                name: None,
                updated: s.updated,
                settings: None,
                own_mode: false,
                raised_by: None,
                last_active: 0,
                pinned: false,
                unread: false,
                archived: false,
                task: None,
            })
            .collect()
    }
}

/// 只有记录的会话：Agent 和它的会话编号。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionTarget {
    pub backend: Backend,
    pub session: String,
}

impl From<&SessionTarget> for DeleteTarget {
    fn from(target: &SessionTarget) -> Self {
        Self {
            id: None,
            backend: target.backend,
            session: Some(target.session.clone()),
        }
    }
}

/// 只有记录的会话的右键菜单里的一项。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionCommand {
    Open,
    OpenWindow,
    Reveal,
    Terminal,
    Fork,
    /// 换 Agent 继续、存成交接文件。
    Pass(super::pass::Pass),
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
pub(in crate::app::agent) fn open_in(window: MenuEntry) -> MenuEntry {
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
        if records.own_dir != dir {
            records.own.clear();
            records.own_dir = dir;
        }
        self.look_up_agent_projects();
    }

    /// 在后台查还没查过的目录属于哪个仓库：目录可能在网络盘或远端，不能在界面线程上查。
    fn look_up_agent_projects(&mut self) {
        let Some(proxy) = self.link.proxy.clone() else {
            return;
        };
        let cwd = self.agent_cwd();
        let records = &mut self.agent.tasks.records;
        let hub = self.link.shared.agents.borrow();
        let overview = hub.overview();
        let dirs = std::iter::once(cwd.as_path())
            .chain(overview.sessions.iter().map(|r| r.dir.as_path()))
            .chain(overview.terminals.iter().map(|r| r.dir.as_path()))
            .chain(records.list.iter().map(|r| Path::new(&r.dir)));
        let mut new = Vec::new();
        for dir in dirs {
            let folder = folder_key(dir);
            if records.looked_up.insert(folder.clone()) {
                new.push((folder, dir.to_path_buf()));
            }
        }
        if new.is_empty() {
            return;
        }
        winc_editor::background::spawn_blocking(move || {
            let found = (new.into_iter())
                .map(|(folder, dir)| (folder, winc_editor::git::project_root(&dir)))
                .collect();
            let _ = proxy.send_event(UserEvent::Agent(AgentEvent::ProjectsFound(found)));
        });
    }

    /// 各目录所属的项目查到了。
    pub(crate) fn agent_projects_found(&mut self, found: Vec<(String, Option<PathBuf>)>) {
        let projects = &mut self.agent.tasks.records.projects;
        for (folder, project) in found {
            match project {
                Some(project) => _ = projects.insert(folder, project),
                None => _ = projects.remove(&folder),
            }
        }
        self.request_redraw();
    }

    pub(in crate::app::agent) fn open_cli_sessions(&mut self) {
        self.find_agent_sessions();
        self.refresh_agent_records();
        self.reset_session_page();
        self.agent.tasks.page = Page::Cli;
        self.agent.tasks.records.own.clear();
        for backend in Backend::ALL {
            self.read_agent_own(backend);
        }
    }

    fn read_agent_own(&mut self, backend: Backend) {
        let program = self.agent_program(backend);
        self.request_redraw();
        let records = &mut self.agent.tasks.records;
        records.own.push((backend, Own::Loading));
        let dir = records.own_dir.clone();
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
        let records = &mut self.agent.tasks.records;
        if dir != records.own_dir {
            return;
        }
        let waiting =
            (records.own.iter_mut()).find(|(b, own)| *b == backend && *own == Own::Loading);
        if let Some((_, own)) = waiting {
            *own = list.map_or_else(Own::Failed, Own::Listed);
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

    /// 续上 `record`：是本窗口的目录时在这里，否则交给开着那个目录的窗口，没有时新开一个。
    pub(in crate::app::agent) fn open_saved_session(&mut self, record: &Record) {
        if self.session_deleting(record) {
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
        (self.agent.tasks.records.list.iter())
            .find(|r| r.backend == target.backend && r.session == target.session)
    }

    /// 还没拿到 Codex 编号的任务只有指挥会话这一份记录。
    pub(in crate::app::agent) fn can_remove_record(&self, record: &Record) -> bool {
        let hub = self.link.shared.agents.borrow();
        !record.pending_cleanup()
            && !hub.overview().sessions.iter().any(|row| {
                (row.integrating || row.worker.as_ref().is_some_and(|w| w.cleanup.is_some()))
                    && (row.matches(record)
                        || (record.backend == Backend::Claude
                            && row.session.is_none()
                            && row
                                .worker
                                .as_ref()
                                .is_some_and(|w| w.lead == record.session)))
            })
            && !hub.parked().any(|s| {
                s.backend == record.backend
                    && s.record_id() == Some(&record.session)
                    && s.integrating()
            })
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
        let mut menu = vec![item(Open), open_in(window), MenuEntry::Separator];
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
            menu.extend(w.integration_menu(!live));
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
                && let Ok(s) = self.agent.chat.saved_worker(&w.lead, w.id)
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
                let mut hub = self.link.shared.agents.borrow_mut();
                if action == TaskCommand::Remove {
                    drop(hub);
                    if row.worker.as_ref().is_some_and(|w| w.tree_root().is_some())
                        && self.remove_agent_task(&row)
                    {
                        self.link.shared.agents.borrow_mut().hold(s);
                    }
                } else {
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
        let name = super::session::clean_name(name);
        // 空的名字 Agent 不收，给它原来的标题。
        let title = name.clone().or_else(|| {
            let target = SessionTarget {
                backend,
                session: id.to_owned(),
            };
            super::session::clean_name(&self.saved_session(&target)?.title)
        });
        saved::rename(backend, id, name);
        if let Some(title) = title {
            let mut hub = self.link.shared.agents.borrow_mut();
            hub.sync(backend, id, alula_agent::sessions::Change::Rename(title));
        }
        self.request_redraw();
    }
}
