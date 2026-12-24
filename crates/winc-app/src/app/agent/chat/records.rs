//! 只有记录的会话：在这里聊过、现在没开着的，和各 Agent 自己存的（包括在命令行里聊的）。它们列在
//! 侧栏的「会话」视图里（见 `tasks::list`），这里管读出来、续上、改名和移除。
//!
//! 在这里聊过的记在 `saved` 里，文件变了才重新读。各 Agent 自己的记录要启动它的命令行或扫它的
//! 目录，所以打开命令行页才在后台去读，见 [`alula_agent::sessions`]。

use std::collections::{HashMap, HashSet};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use alula_agent::chat::{Backend, SessionInfo};

use super::saved::{self, Record, Saved, dir_key};
use crate::app::agent::hub::AgentHub;
use crate::app::agent::tasks::{DeleteTarget, Overview, list::folder_key};

mod ui;

pub use ui::SessionCommand;
pub(in crate::app::agent) use ui::open_in;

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

    /// 窗口在目录 `dir`；换了目录时收起各 Agent 自己的记录。
    fn enter(&mut self, dir: PathBuf) {
        if self.own_dir != dir {
            self.own.clear();
            self.own_dir = dir;
        }
    }

    /// 还没查过属于哪个仓库的目录，连同它的 [`folder_key`]；取出来就算查过了。
    fn new_dirs(&mut self, cwd: &Path, overview: &Overview) -> Vec<(String, PathBuf)> {
        let dirs = std::iter::once(cwd)
            .chain(overview.sessions.iter().map(|r| r.dir.as_path()))
            .chain(overview.terminals.iter().map(|r| r.dir.as_path()))
            .chain(self.list.iter().map(|r| Path::new(&r.dir)));
        let mut new = Vec::new();
        for dir in dirs {
            let folder = folder_key(dir);
            if self.looked_up.insert(folder.clone()) {
                new.push((folder, dir.to_path_buf()));
            }
        }
        new
    }

    /// 各目录所属的项目查到了。
    fn projects_found(&mut self, found: Vec<(String, Option<PathBuf>)>) {
        let projects = &mut self.projects;
        for (folder, project) in found {
            match project {
                Some(project) => _ = projects.insert(folder, project),
                None => _ = projects.remove(&folder),
            }
        }
    }

    /// 收起各 Agent 自己的记录，下面重新读。
    fn clear_own(&mut self) {
        self.own.clear();
    }

    /// 开始读 `backend` 自己的记录，返回要读的目录。
    fn read_own(&mut self, backend: Backend) -> PathBuf {
        self.own.push((backend, Own::Loading));
        self.own_dir.clone()
    }

    /// 目录 `dir` 下 `backend` 自己的会话读到了，返回列表有没有变；换了目录的不要。
    fn own_listed(
        &mut self,
        backend: Backend,
        dir: &Path,
        list: Result<Vec<SessionInfo>, ErrorKind>,
    ) -> bool {
        if dir != self.own_dir {
            return false;
        }
        let waiting = (self.own.iter_mut()).find(|(b, own)| *b == backend && *own == Own::Loading);
        let Some((_, own)) = waiting else {
            return false;
        };
        *own = list.map_or_else(Own::Failed, Own::Listed);
        true
    }

    /// 记录里的会话 `target`。
    fn find(&self, target: &SessionTarget) -> Option<&Record> {
        (self.list.iter()).find(|r| r.backend == target.backend && r.session == target.session)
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

/// 查 `dirs`（见 [`Records::new_dirs`]）各属于哪个仓库。目录可能在网络盘或远端，要放在后台线程上。
fn find_projects(dirs: Vec<(String, PathBuf)>) -> Vec<(String, Option<PathBuf>)> {
    (dirs.into_iter())
        .map(|(folder, dir)| (folder, winc_editor::git::project_root(&dir)))
        .collect()
}

impl AgentHub {
    /// 还没拿到 Codex 编号的任务只有指挥会话这一份记录。
    fn can_remove_record(&self, record: &Record) -> bool {
        !record.pending_cleanup()
            && !self.overview().sessions.iter().any(|row| {
                (row.integrating || row.worker.as_ref().is_some_and(|w| w.cleanup.is_some()))
                    && (row.matches(record)
                        || (record.backend == Backend::Claude
                            && row.session.is_none()
                            && row
                                .worker
                                .as_ref()
                                .is_some_and(|w| w.lead == record.session)))
            })
            && !self.parked().any(|s| {
                s.backend == record.backend
                    && s.record_id() == Some(&record.session)
                    && s.integrating()
            })
    }

    /// 只有记录的会话改名为 `name`，空的是去掉名字；`title` 是它原来的标题。
    fn rename_record(&mut self, backend: Backend, id: &str, name: &str, title: Option<&str>) {
        let name = super::session::clean_name(name);
        // 空的名字 Agent 不收，给它原来的标题。
        let title = (name.clone()).or_else(|| super::session::clean_name(title?));
        saved::rename(backend, id, name);
        if let Some(title) = title {
            self.sync(backend, id, alula_agent::sessions::Change::Rename(title));
        }
    }
}
