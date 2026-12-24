//! 核心在后台运行的程序：`git`、准备命令用的 shell 环境，和在哪里运行它们。
//!
//! 程序路径、环境和信任规则由外壳随 [`AgentSettings`](crate::AgentSettings) 交来，核心自己建
//! [`Git`]，不借窗口的。每件事各建一个：设置和信任都是那一刻的，仓库的配置也重新检查一遍。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use winc_config::Config;
use winc_editor::git::Git;
use winc_editor::shell::Shell;
use winc_i18n::t;

use crate::Waker;

/// 在后台取得 `git`，没有时为 `None`。
pub type FindGit = Arc<dyn Fn() -> Option<Git> + Send + Sync>;

/// 建 [`Git`]、运行准备命令要用的。
#[derive(Debug, Clone, Default)]
pub struct Tools {
    /// 用户 shell 的环境。
    pub shell: Shell,
    /// 设置的 `git` 程序；没设置时在 `PATH` 里找。
    git_path: Option<String>,
    /// 信任所有仓库的配置。
    trust_all: bool,
    /// 远端的仓库没有提交者身份时借用本机的。
    borrow_identity: bool,
    /// 用户信任过的仓库和当时配置的指纹；配置变了就不算。
    pub trusted: Vec<(PathBuf, u64)>,
    /// 建工作树时要复制的被忽略的文件。
    worktree_copy: Vec<String>,
}

/// 环境是整个进程共用的一份，不比较。
impl PartialEq for Tools {
    fn eq(&self, other: &Self) -> bool {
        let Self {
            shell: _,
            git_path,
            trust_all,
            borrow_identity,
            trusted,
            worktree_copy,
        } = self;
        *git_path == other.git_path
            && *trust_all == other.trust_all
            && *borrow_identity == other.borrow_identity
            && *trusted == other.trusted
            && *worktree_copy == other.worktree_copy
    }
}

impl Eq for Tools {}

impl Tools {
    /// 从配置里取；环境和信任过的仓库不在配置里，由外壳另外填。
    pub(crate) fn new(config: &Config) -> Self {
        Self {
            shell: Shell::default(),
            git_path: config.git_path.clone(),
            trust_all: config.git_trust_all_repositories == Some(true),
            borrow_identity: config.remote_git_identity == Some(true),
            trusted: Vec::new(),
            worktree_copy: config.git_worktree_copy.clone(),
        }
    }

    /// 建一个 `git`。第一次要等 shell 的环境，只在后台调用。
    ///
    /// # Errors
    ///
    /// 找不到能用的 `git` 时返回要告诉用户的原因。
    pub fn git(&self) -> Result<Git, String> {
        let git = Git::find_with(&self.shell, self.git_path.as_deref())
            .map_err(|e| t!("git-unusable", error = e.to_string()))?;
        git.trust_all(self.trust_all);
        git.borrow_identity(self.borrow_identity);
        for (root, fingerprint) in &self.trusted {
            git.trust(root, *fingerprint);
        }
        Ok(git)
    }

    /// 留给会话在后台用的，见 [`Tools::git`]。
    pub(crate) fn find_git(&self) -> FindGit {
        let tools = self.clone();
        Arc::new(move || tools.git().ok())
    }

    /// 要复制到新工作树的被忽略的文件。
    pub(crate) fn worktree_copy(&self) -> &[String] {
        &self.worktree_copy
    }
}

/// 在后台做 `job`，做完叫醒会话 `id`。没有叫醒的办法（测试）时没人会再来取结果，就地做完。
pub(crate) fn spawn(waker: Option<Waker>, id: u64, job: impl FnOnce() + Send + 'static) {
    match waker {
        Some(waker) => {
            let wake = waker.session(id);
            winc_editor::background::spawn_blocking(move || {
                job();
                wake();
            });
        }
        None => winc_backend::remote::allow_blocking(job),
    }
}

/// 传给仓库 `repo` 的 `git` 的目录参数：仓库在 WSL 发行版里时是发行版内的写法。
pub(crate) fn path_arg(repo: &Path, dir: &Path) -> String {
    winc_editor::host::arg(repo, dir)
}
