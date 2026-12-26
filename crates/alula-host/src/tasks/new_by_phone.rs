//! 手机上新建任务：在新工作树里让 Agent 干活，和窗口里的「新工作树」（见 [`super::new`]）走同一套准备。
//!
//! 不同的是仓库不一定开在窗口里：有哪些分支、现在在哪个分支上，要到后台读了才知道，所以分支名、目录和
//! 基准也在后台定。准备命令只运行用户同意过的；没同意过时先停在卡片上问（见 [`super::consent`]），什么都不建。

use std::path::{Path, PathBuf};

use winc_editor::format::Cancel;
use winc_editor::git::{self, Git, Head};
use winc_i18n::t;

use super::super::chat::Session;
use super::new::{TaskInfo, TreeJob, branch_name};
use super::setup::{Setup, SetupApprovals};
use crate::chat::remote::Message;
use crate::{AgentSettings, Waker};

/// 为什么不能在这里建工作树。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoTree {
    /// 不在本机的 Git 仓库里。
    NotRepository,
    /// 准备命令还没有同意过。
    SetupUnapproved,
}

/// 新工作树从哪里来、放在哪里。
#[derive(Debug, Clone)]
pub(super) struct Place {
    /// 用户选的目录所在的工作树：新分支从它现在的分支开始。
    from: PathBuf,
    /// 设置里放工作树的目录，和用户目录。
    folder: Option<String>,
    home: Option<PathBuf>,
}

impl Place {
    /// 定下分支名、基准和目录。要读仓库，在后台做。
    pub(super) fn settle(
        &self,
        git: &Git,
        task: &TaskInfo,
        cancel: &Cancel,
    ) -> Result<(TaskInfo, PathBuf), String> {
        let status = git.status(&self.from, cancel)?;
        let base = match (status.head, status.oid) {
            (_, None) => return Err(t!("agent-task-no-commit").to_owned()),
            (Some(Head::Branch(name)), _) => name,
            (_, Some(oid)) => oid,
        };
        let branches = git.branches(&self.from, cancel)?;
        let taken =
            |name: &str| (branches.iter()).any(|b| !b.remote && b.name.eq_ignore_ascii_case(name));
        let mut branch = task.branch.clone();
        let mut n = 2;
        while taken(&branch) {
            branch = format!("{}-{n}", task.branch);
            n += 1;
        }
        let dir = self.dir(&task.repo, &branch);
        let repo = task.repo.clone();
        Ok((TaskInfo { repo, branch, base }, dir))
    }

    fn dir(&self, repo: &Path, branch: &str) -> PathBuf {
        git::worktree_dir(repo, self.folder.as_deref(), self.home.as_deref(), branch)
    }
}

/// 核对过、可以开始的任务。
#[derive(Debug)]
pub struct PhoneTree {
    repo: PathBuf,
    place: Place,
    /// 建好后运行的准备命令，只会是用户同意过的。
    pub setup: Option<Setup>,
    /// 用户定的分支名；没定时从第一条消息里取。
    pub(crate) branch: Option<String>,
}

impl PhoneTree {
    /// 能不能从目录 `project` 建工作树，建的话按 `settings` 放。
    ///
    /// # Errors
    ///
    /// 不能时返回原因。
    pub fn find(
        project: &Path,
        settings: &AgentSettings,
        approvals: &impl SetupApprovals,
    ) -> Result<Self, NoTree> {
        match Self::find_or_ask(project, settings, approvals)? {
            (tree, None) => Ok(tree),
            (_, Some(_)) => Err(NoTree::SetupUnapproved),
        }
    }

    /// 同 [`PhoneTree::find`]，准备命令没同意过时一起返回它，要先问用户。
    ///
    /// # Errors
    ///
    /// 不在本机的 Git 仓库里时返回原因。
    pub(crate) fn find_or_ask(
        project: &Path,
        settings: &AgentSettings,
        approvals: &impl SetupApprovals,
    ) -> Result<(Self, Option<Setup>), NoTree> {
        let local = |dir: &Path| {
            !winc_backend::is_remote(dir) && winc_editor::wsl::locate_here(dir).is_none()
        };
        let (from, repo) = (local(project).then(|| git::find_root(project)).flatten())
            .and_then(|from| Some((git::project_root(&from)?, from)))
            .map(|(repo, from)| (from, repo))
            .ok_or(NoTree::NotRepository)?;
        let unapproved = approvals.unapproved(&repo).map(|(setup, _)| setup);
        let setup = match unapproved {
            Some(_) => None,
            None => approvals.approved(&repo),
        };
        let tree = PhoneTree {
            setup,
            place: Place {
                from,
                folder: settings.worktree_root.clone(),
                home: settings.home.clone(),
            },
            repo,
            branch: None,
        };
        Ok((tree, unapproved))
    }

    /// 主工作树的目录。
    pub(super) fn repo(&self) -> &Path {
        &self.repo
    }

    /// 在后台为 `session` 建工作树，建好后在那里启动 Agent，发出设备发来的 `first`。
    pub fn start(
        self,
        session: &mut Session,
        first: Message,
        settings: &AgentSettings,
        waker: Option<Waker>,
    ) {
        let job = self.begin(session, &first.text, settings, waker.clone());
        session.queue_first(first);
        job.spawn(settings, waker);
    }

    /// 同 [`PhoneTree::start`]，消息 `text` 已经排着了。
    pub(super) fn resume(
        self,
        session: &mut Session,
        text: &str,
        settings: &AgentSettings,
        waker: Option<Waker>,
    ) {
        let job = self.begin(session, text, settings, waker.clone());
        job.spawn(settings, waker);
    }

    /// `session` 变成工作树任务，返回要在后台建的工作树。`text` 是第一条消息，由调用方排上。
    fn begin(
        self,
        session: &mut Session,
        text: &str,
        settings: &AgentSettings,
        waker: Option<Waker>,
    ) -> TreeJob {
        let PhoneTree {
            repo,
            place,
            setup,
            branch,
        } = self;
        // 先按没有重名的显示，后台定下来以后再改。
        let branch = branch.unwrap_or_else(|| branch_name(text, |_| false));
        let dir = place.dir(&repo, &branch);
        session.dir.clone_from(&dir);
        session.task = Some(TaskInfo {
            repo,
            branch,
            base: "HEAD".to_owned(),
        });
        let mut job = session.prepare_tree(waker, settings, text, dir, setup, None);
        job.phone = Some(place);
        job
    }
}
