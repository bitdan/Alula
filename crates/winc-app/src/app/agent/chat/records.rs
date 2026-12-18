//! 只有记录的会话：在这里聊过、现在没开着的，和各 Agent 自己存的（包括在命令行里聊的）。它们列在
//! 侧栏的「会话」视图里（见 `tasks::list`），这里管读出来、续上、改名和移除。
//!
//! 在这里聊过的记在 `saved` 里，文件变了才重新读。各 Agent 自己的记录要启动它的命令行或扫它的
//! 目录，所以点了那一行才在后台去读，见 [`winc_agent::sessions`]。

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::Instant;

use winc_agent::chat::{Backend, SessionInfo};
use winc_i18n::t;

use super::saved::{self, Record, Saved, dir_key};
use crate::app::agent::tasks::TaskAction;
use crate::app::input::context_menu::{MenuCommand, MenuEntry};
use crate::app::{App, NoticeKind, UserEvent};

/// 一个窗口里读出来的记录。
#[derive(Debug, Default)]
pub(crate) struct Records {
    /// 在这里聊过的会话，最近用过的在前。
    pub list: Vec<Record>,
    /// `list` 是记录第几次改动以后读的；`None` 时要重新读。
    read: Option<u64>,
    /// 展开了的 Agent 自己的记录，属于目录 `own_dir`。
    own: Vec<(Backend, Own)>,
    own_dir: PathBuf,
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
    /// 下次要用时重新读：别的 Alula 进程也可能改过。
    pub(crate) fn forget_read(&mut self) {
        self.read = None;
    }

    /// `backend` 自己的记录；没展开时为 `None`。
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
                dir: dir_key(&self.own_dir),
                backend,
                session: s.id.clone(),
                title: s.title.clone(),
                name: None,
                updated: s.updated,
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

/// 只有记录的会话的右键菜单里的一项。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionCommand {
    Open,
    Rename,
    Remove,
}

impl SessionCommand {
    pub(crate) fn label(self) -> &'static str {
        match self {
            SessionCommand::Open => t!("agent-task-menu-open"),
            SessionCommand::Rename => t!("agent-task-menu-rename"),
            SessionCommand::Remove => t!("agent-session-menu-remove"),
        }
    }
}

impl App {
    /// 记录变过时重新读；换了目录时收起各 Agent 自己的记录。
    pub(crate) fn refresh_agent_records(&mut self) {
        let dir = self.agent_cwd();
        let records = &mut self.agent.tasks.records;
        let version = saved::version();
        if records.read != Some(version) {
            records.list = Saved::load().sessions;
            records.read = Some(version);
        }
        if records.own_dir != dir {
            records.own.clear();
            records.own_dir = dir;
        }
    }

    /// 点了 `backend` 自己的记录那一行：展开着时收起，否则去读。
    pub(in crate::app::agent) fn toggle_agent_own(&mut self, backend: Backend) {
        self.refresh_agent_records();
        let program = self.agent_program(backend);
        self.request_redraw();
        let records = &mut self.agent.tasks.records;
        if records.own(backend).is_some() {
            records.own.retain(|(b, _)| *b != backend);
            return;
        }
        records.own.push((backend, Own::Loading));
        let dir = records.own_dir.clone();
        if let Some(proxy) = self.link.proxy.clone() {
            winc_editor::background::spawn_blocking(move || {
                let list = winc_agent::sessions::list(backend, &dir, program.as_deref())
                    .map_err(|e| e.kind());
                let _ = proxy.send_event(UserEvent::AgentSessionsListed(backend, dir, list));
            });
        }
    }

    /// 目录 `dir` 下 `backend` 自己的会话读到了；已经收起或换了目录的不要。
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

    /// 续上 `record`：是本窗口的目录时在这里，否则交给开着那个目录的窗口，没有时新开一个。
    pub(in crate::app::agent) fn open_saved_session(&mut self, record: &Record) {
        let dir = PathBuf::from(&record.dir);
        if winc_editor::same_folder(&dir, &self.agent_cwd()) {
            self.resume_agent_record(record);
            return;
        }
        if !winc_backend::fs::is_dir(&dir) {
            let name = winc_editor::display_name(&dir).into_owned();
            self.notify(
                NoticeKind::Warning,
                t!("agent-sessions-dir-gone", name = name),
            );
            return;
        }
        let action = TaskAction::Resume {
            record: record.clone(),
            since: Instant::now(),
        };
        self.link.shared.agents.borrow_mut().push_action(action);
        let request = crate::winc::Request::NewWindow(Some(dir));
        self.link.shared.request(request);
    }

    /// 在本窗口续上 `record`，打开聊天。
    pub(crate) fn resume_agent_record(&mut self, record: &Record) {
        self.sync_agent_folder();
        self.load_agent_saved();
        self.open_agent_record(record.backend, &record.session, &record.title);
        self.open_agent_chat();
    }

    /// 记录里的会话 `target`。
    fn saved_session(&self, target: &SessionTarget) -> Option<&Record> {
        (self.agent.tasks.records.list.iter())
            .find(|r| r.backend == target.backend && r.session == target.session)
    }

    /// 只有记录的会话的右键菜单。
    pub(in crate::app) fn agent_session_context_menu(
        &self,
        target: &SessionTarget,
    ) -> Vec<MenuEntry> {
        if self.saved_session(target).is_none() {
            return Vec::new();
        }
        let item = |command| MenuEntry::Item(MenuCommand::AgentSession(command), true);
        vec![
            item(SessionCommand::Open),
            item(SessionCommand::Rename),
            item(SessionCommand::Remove),
        ]
    }

    /// 执行只有记录的会话的右键菜单。
    pub(in crate::app) fn run_agent_session_menu(
        &mut self,
        command: MenuCommand,
        target: SessionTarget,
    ) {
        let MenuCommand::AgentSession(command) = command else {
            return;
        };
        let Some(record) = self.saved_session(&target).cloned() else {
            return;
        };
        match command {
            SessionCommand::Open => self.open_saved_session(&record),
            SessionCommand::Rename => {
                let mut field = crate::app::TextField::default();
                field.set_text(record.name.as_deref().unwrap_or(&record.title));
                self.show_form_dialog(
                    crate::app::git::form::FormKind::RenameSession(target.backend, target.session),
                    field,
                    crate::layout::DialogPart::Branch,
                );
            }
            // 只删这里的记录，Agent 自己的会话文件不动：在它自己的记录里还找得到。
            SessionCommand::Remove => saved::forget(target.backend, &target.session),
        }
        self.request_redraw();
    }

    /// 只有记录的会话改名为 `name`；空的是改回第一个问题。
    pub(in crate::app) fn rename_agent_record(&mut self, backend: Backend, id: &str, name: &str) {
        let name = super::session::clean_name(name);
        saved::rename(backend, id, name);
        self.request_redraw();
    }
}
