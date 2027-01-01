//! 没有窗口时移除任务的工作树，分四步：
//!
//! 1. [`AgentHub::ask_remove`]：会话停着没有，得到 [`RemoveCheck`]；
//! 2. [`RemoveCheck::run`]（后台）：工作树能不能移除、里面有什么会丢，得到 [`RemovePlan`]，由外壳
//!    告诉用户；
//! 3. [`AgentHub::begin_remove`]：用户确认以后再核对一遍会话，结束它们的进程，得到 [`RemoveJob`]；
//! 4. [`RemoveJob::run`]（后台）：再核对一遍工作树（动手以前想先看有没有变，用 [`RemovePlan::unchanged`]），目录移到废纸篓，去掉 Git 的记录，最后按用户
//!    选的删分支。做完交给 [`AgentHub::remove_finished`]。
//!
//! 锁定的、主工作树、外壳正开着的、里面还有会话在做事的一律不动。有没提交的改动或找不回的提交时，
//! 要用户看过现在这份检查结果；看过以后有一点不一样都要重新确认，包括同一个文件又改过。桌面走它自己的「移除工作树」流程，
//! 工作树本身能不能移除的判断和 [`removable`](super::removable) 是同一份。

use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use winc_editor::format::Cancel;
use winc_editor::git::{Git, SnapshotBranch, Worktree, WorktreeCheck};
use winc_i18n::t;

use super::{NoRemove, Removing, at_work, delete_tree_branch, movable, same_dir};
use crate::Tools;
use crate::chat::lead::integrate::inside;
use crate::chat::saved::Saved;
use crate::hub::AgentHub;
use crate::tasks::TaskRow;

/// 移到废纸篓没成时隔多久再试：刚结束的进程可能还占着目录。
const TRASH_RETRIES: [u64; 3] = [150, 350, 700];

/// 一个没跟踪的目录里最多看多少个文件变没变。
const LOOKED: usize = 5_000;

/// 把目录移到废纸篓，由外壳给。
pub type Trash<'a> = dyn Fn(&Path) -> io::Result<()> + 'a;

/// 为什么没有移除。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoveError {
    /// 不许移除。
    No(NoRemove),
    /// 有会丢的内容，用户还没看过这份检查结果；或者看过以后变了。
    Unconfirmed(WorktreeCheck),
    /// 这台机器没有废纸篓，会直接删掉，用户还没同意。
    Forever,
    /// 没查成，附上原因。
    Failed(String),
    /// 目录没能移走，附上原因。
    Trash(String),
    /// 目录移走了，Git 的记录没去掉，附上原因。
    LeftRecord(String),
    /// 工作树移除了，分支没删掉，附上原因。
    LeftBranch(String),
}

/// 用户的回答。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RemoveConsent {
    /// 有会丢的内容时，用户看过的检查结果。
    pub seen: Option<WorktreeCheck>,
    /// 没有废纸篓时直接删掉。
    pub forever: bool,
    /// 连分支一起删。快照分支还没并入（[`RemovePlan::check`] 的 `merged` 为假）时删了就找不回，外壳要
    /// 先向用户写明。
    pub delete_branch: bool,
}

/// 移除后能一起删的分支。
#[derive(Debug, Clone)]
pub enum TreeBranch {
    /// 并行任务的快照分支。
    Snapshot(SnapshotBranch),
    /// 普通任务的，已经合并了。
    Merged(String),
    /// 不能删，留着；附上要告诉用户的原因。
    Kept(String),
}

/// 要在后台查的，见 [`RemoveCheck::run`]。
#[derive(Debug)]
pub struct RemoveCheck {
    row: TaskRow,
    repo: PathBuf,
    root: PathBuf,
    around: Around,
}

/// 会跟着没了的会话。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Around {
    /// 有几段，只有记录的也算。
    pub sessions: usize,
    /// 里面有后台任务在跑。
    pub background: bool,
}

/// 查好了、等用户确认的移除。
#[derive(Debug)]
pub struct RemovePlan {
    id: u64,
    repo: PathBuf,
    root: PathBuf,
    /// 里面有什么会丢。
    pub check: WorktreeCheck,
    /// 分支怎么处理。
    pub branch: TreeBranch,
    /// 签出的分支。
    pub name: Option<String>,
    /// 会跟着没了的会话。
    pub around: Around,
    /// 查的时候里面的样子，见 [`look`]。
    looked: u64,
}

/// 确认过、要在后台做的移除，见 [`RemoveJob::run`]。
#[derive(Debug)]
pub struct RemoveJob {
    plan: RemovePlan,
    consent: RemoveConsent,
}

/// 移除以后有东西找不回来。
fn loses(check: &WorktreeCheck) -> bool {
    check.changed + check.untracked + check.unreachable + check.ignored + check.hidden > 0
}

/// 要丢的内容用户看过没有。
fn agreed(check: &WorktreeCheck, consent: &RemoveConsent) -> Result<(), RemoveError> {
    if loses(check) && consent.seen.as_ref() != Some(check) {
        return Err(RemoveError::Unconfirmed(*check));
    }
    Ok(())
}

/// 工作树 `root` 现在的样子：在哪个提交、哪个分支上，哪些文件没提交，各有多大、什么时候改的。只数个数
/// 看不出同一个文件又改过。
fn look(git: &Git, root: &Path) -> Result<u64, RemoveError> {
    let status = (git.status(root, &Cancel::default())).map_err(RemoveError::Failed)?;
    let mut hasher = DefaultHasher::new();
    format!("{:?} {:?}", status.head, status.oid).hash(&mut hasher);
    for entry in &status.entries {
        format!("{entry:?}").hash(&mut hasher);
        look_at(&entry.path, &mut { LOOKED }, &mut hasher);
    }
    Ok(hasher.finish())
}

/// 记下 `path` 的大小和修改时间；是目录（整个没跟踪的）时连里面的，最多再看 `left` 个。
#[allow(
    clippy::disallowed_methods,
    reason = "只用于本机目录：远端仓库不能建工作树任务"
)]
fn look_at(path: &Path, left: &mut usize, hasher: &mut DefaultHasher) {
    let Ok(found) = std::fs::symlink_metadata(path) else {
        return;
    };
    path.hash(hasher);
    (found.len(), found.modified().ok()).hash(hasher);
    if !found.is_dir() {
        return;
    }
    let inside = std::fs::read_dir(path).into_iter().flatten().flatten();
    let mut inside: Vec<PathBuf> = inside.map(|one| one.path()).take(*left).collect();
    inside.sort();
    *left -= inside.len();
    for one in inside {
        look_at(&one, left, hasher);
    }
}

/// `root` 现在的检查结果；`worktrees` 里已经核对过它能移除。
fn check(
    git: &Git,
    repo: &Path,
    root: &Path,
    worktrees: &[Worktree],
) -> Result<WorktreeCheck, RemoveError> {
    let worktree = (worktrees.iter()).find(|w| same_dir(&w.path, root));
    let worktree = worktree.ok_or(RemoveError::No(NoRemove::Elsewhere))?;
    git.check_worktree(repo, worktree, &Cancel::default())
        .map_err(RemoveError::Failed)
}

impl RemoveCheck {
    /// 要移除的目录。
    pub fn dir(&self) -> &Path {
        &self.root
    }

    /// 查工作树能不能移除、里面有什么会丢。要运行 `git`，在后台做。
    ///
    /// # Errors
    ///
    /// 不许移除或查不出来时返回原因。
    pub fn run(self, tools: &Tools) -> Result<RemovePlan, RemoveError> {
        let git = tools.git().map_err(RemoveError::Failed)?;
        let cancel = Cancel::default();
        let (repo, root) = (self.repo, self.root);
        let worktrees = (git.worktrees(&repo, &cancel)).map_err(RemoveError::Failed)?;
        let i = movable(&root, &worktrees, None).map_err(RemoveError::No)?;
        if self
            .row
            .branch
            .as_deref()
            .is_some_and(|expected| worktrees[i].branch() != Some(expected))
        {
            return Err(RemoveError::Failed(t!("workspace-mismatch").to_owned()));
        }
        // 先记下样子再数：中间变了的，动手以前会看出来。
        let looked = look(&git, &root)?;
        let check = check(&git, &repo, &root, &worktrees)?;
        let name = worktrees[i].branch().map(str::to_owned);
        let snapshot = self.row.worker.as_ref().is_some_and(|w| w.tree.is_some());
        let branch = match (self.row.branch, worktrees[i].branch()) {
            (Some(branch), _) if snapshot => {
                match git.snapshot_branch(&repo, &root, &branch, &cancel) {
                    Ok(found) => TreeBranch::Snapshot(found),
                    Err(reason) => TreeBranch::Kept(t!(
                        "agent-task-remove-branch-kept",
                        branch = branch,
                        reason = reason
                    )),
                }
            }
            (_, Some(branch)) if check.merged => TreeBranch::Merged(branch.to_owned()),
            (_, Some(branch)) => {
                TreeBranch::Kept(t!("agent-task-remove-unmerged-kept", branch = branch))
            }
            // 没有签出分支。
            (_, None) => TreeBranch::Kept(String::new()),
        };
        Ok(RemovePlan {
            id: self.row.id,
            repo,
            root,
            check,
            branch,
            name,
            around: self.around,
            looked,
        })
    }
}

impl RemovePlan {
    /// 有没提交的改动或找不回的提交，要用户看过 `check` 再确认。
    pub fn loses(&self) -> bool {
        loses(&self.check)
    }

    /// 要移除的目录。
    pub fn dir(&self) -> &Path {
        &self.root
    }

    /// 现在还能不能移除，和查的时候是不是一样。要运行 `git`，在后台做。
    ///
    /// # Errors
    ///
    /// 不能移除、变了或查不出来时返回原因。
    pub fn unchanged(&self, tools: &Tools) -> Result<(), RemoveError> {
        let git = tools.git().map_err(RemoveError::Failed)?;
        let (repo, root) = (&self.repo, &self.root);
        let worktrees = (git.worktrees(repo, &Cancel::default())).map_err(RemoveError::Failed)?;
        movable(root, &worktrees, None).map_err(RemoveError::No)?;
        let now = check(&git, repo, root, &worktrees)?;
        if now != self.check || look(&git, root)? != self.looked {
            return Err(RemoveError::Unconfirmed(now));
        }
        Ok(())
    }
}

impl RemoveJob {
    /// 移除工作树，要在后台做。`trash` 把目录移到废纸篓；这台机器没有废纸篓时为 `None`。返回要告诉
    /// 用户的话，可能为空。
    ///
    /// # Errors
    ///
    /// 不许移除、确认以后又变了或没成时返回原因；目录移走了的只有 [`RemoveError::LeftRecord`] 和
    /// [`RemoveError::LeftBranch`]。
    pub fn run(&self, tools: &Tools, trash: Option<&Trash<'_>>) -> Result<String, RemoveError> {
        let RemovePlan {
            repo, root, branch, ..
        } = &self.plan;
        if trash.is_none() && !self.consent.forever {
            return Err(RemoveError::Forever);
        }
        let git = tools.git().map_err(RemoveError::Failed)?;
        // 确认期间可能锁上了、又改了文件。
        self.plan.unchanged(tools)?;
        if let Some(trash) = trash {
            retried(root, || trash(root)).map_err(|e| RemoveError::Trash(e.to_string()))?;
        }
        let target = crate::tools::path_arg(repo, root);
        // 目录已经不在时只删这一个工作树的记录，不用 `prune`。
        let args = ["worktree", "remove", "--force", "--end-of-options", &target];
        retried(root, || git.operate(repo, &args).map_err(io::Error::other)).map_err(|e| {
            let error = e.to_string();
            match winc_backend::fs::is_dir(root) {
                true => RemoveError::Trash(error),
                false => RemoveError::LeftRecord(error),
            }
        })?;
        if !self.consent.delete_branch {
            return Ok(String::new());
        }
        let deleted = match branch {
            TreeBranch::Snapshot(branch) => delete_tree_branch(&git, repo, branch),
            TreeBranch::Merged(name) => {
                let args = ["branch", "--delete", "--end-of-options", name];
                match git.operate(repo, &args) {
                    Ok(_) => Ok(t!("git-worktree-branch-deleted", branch = name.as_str())),
                    Err(e) => Err(t!(
                        "git-worktree-branch-delete-failed",
                        branch = name.as_str(),
                        error = e
                    )),
                }
            }
            TreeBranch::Kept(reason) => Ok(reason.clone()),
        };
        deleted.map_err(RemoveError::LeftBranch)
    }
}

/// 做 `job`，没成而目录 `root` 还在时隔一会儿再试；用户在系统的询问里取消了的不再问。
///
/// # Errors
///
/// 一直没成时返回最后一次的原因。
pub fn retried<T>(root: &Path, job: impl Fn() -> io::Result<T>) -> io::Result<T> {
    let mut done = job();
    for pause in TRASH_RETRIES {
        let Err(error) = &done else {
            break;
        };
        if error.kind() == io::ErrorKind::Interrupted || !winc_backend::fs::is_dir(root) {
            break;
        }
        std::thread::sleep(Duration::from_millis(pause));
        done = job();
    }
    done
}

impl AgentHub {
    /// 在工作树 `root` 里的会话现在的样子：停放着的当场看，窗口里的按最近一次汇总。
    fn rows_inside(&self, root: &Path) -> Vec<TaskRow> {
        let parked = self.parked().map(|s| s.row(None));
        let shown = (self.overview.sessions.iter()).filter(|r| r.window.is_some());
        (parked.chain(shown.cloned()))
            .filter(|r| inside(&r.dir, root))
            .collect()
    }

    /// 工作树 `root` 移除以后，会跟着没了的会话。
    fn around(&self, root: &Path) -> Around {
        let live: Vec<_> = self.parked().filter(|s| inside(&s.dir, root)).collect();
        let saved = Saved::load().sessions.into_iter().filter(|r| {
            // 和 `saved::forget_dir` 去掉的一样。
            same_dir(Path::new(&r.dir), root)
                && !live
                    .iter()
                    .any(|s| s.backend == r.backend && s.record_id() == Some(r.session.as_str()))
        });
        Around {
            sessions: live.len() + saved.count(),
            background: live.iter().any(|s| s.background_running()),
        }
    }

    /// 要移除会话 `id` 的工作树，它停放着，或者只有记录：停着时返回要在后台查的。`open` 是外壳（窗口、终端）
    /// 正开着的目录。
    ///
    /// # Errors
    ///
    /// 没有这段会话、它不是工作树任务、正开着，或者还没停下时返回原因。
    pub fn ask_remove(&self, id: u64, open: &[PathBuf]) -> Result<RemoveCheck, NoRemove> {
        if (self.overview.sessions.iter()).any(|r| r.id == id && r.window.is_some()) {
            return Err(NoRemove::Open);
        }
        let session = (self.parked().find(|s| s.id == id)).or_else(|| self.phone.shelf.session(id));
        let row = session.ok_or(NoRemove::Elsewhere)?.row(None);
        let repo = row.repo.clone().ok_or(NoRemove::Elsewhere)?;
        if row.integrating || row.worker.as_ref().is_some_and(|w| w.cleanup.is_some()) {
            return Err(NoRemove::Busy);
        }
        let tree = row.worker.as_ref().and_then(|w| w.tree_root());
        let root = tree.unwrap_or(&row.dir).to_owned();
        // 不只看这一段：同一个工作树里（包括子目录）别的会话在做事也不行。
        let related = self.rows_inside(&root);
        if at_work(&row) || related.iter().any(at_work) {
            return Err(NoRemove::Busy);
        }
        let shown = related.iter().any(|r| r.window.is_some());
        if shown || open.iter().any(|dir| inside(dir, &root)) {
            return Err(NoRemove::Open);
        }
        let around = self.around(&root);
        Ok(RemoveCheck {
            row,
            repo,
            root,
            around,
        })
    }

    /// 用户按 `consent` 确认了 `plan`：结束这个工作树里各段会话的进程，返回要在后台做的。`open` 是
    /// 外壳（窗口、终端）正开着的目录。
    ///
    /// # Errors
    ///
    /// 有会丢的内容却没有确认过、会话又忙起来了、目录正开着时返回原因，什么都不动。
    pub fn begin_remove(
        &mut self,
        plan: RemovePlan,
        consent: RemoveConsent,
        open: &[PathBuf],
    ) -> Result<RemoveJob, RemoveError> {
        agreed(&plan.check, &consent)?;
        let now = (self.ask_remove(plan.id, open)).map_err(RemoveError::No)?;
        // 看过以后才开始跑的后台任务、多出来的会话，用户不知道会跟着没了。
        let (now_around, seen) = (now.around, plan.around);
        if now_around.sessions > seen.sessions || now_around.background && !seen.background {
            return Err(RemoveError::Unconfirmed(plan.check));
        }
        let root = &plan.root;
        let mut related = self.rows_inside(root);
        if !related.iter().any(|r| r.id == plan.id) {
            // 只有记录，没有进程；记下它，移除时不再打开。
            related.push(now.row);
        }
        // 进程的工作目录在工作树里，Windows 上占着目录就移不走。
        for row in related {
            self.with_parked(row.id, crate::chat::Session::release);
            self.removing.push(Removing {
                id: row.id,
                dir: root.clone(),
                since: Instant::now(),
            });
        }
        Ok(RemoveJob { plan, consent })
    }

    /// `job` 在后台做完了；没成时那些会话接着能用。移除了的由 [`AgentHub::take_removed`] 收走。
    pub fn remove_finished(&mut self, job: &RemoveJob) {
        let root = &job.plan.root;
        if winc_backend::fs::is_dir(root) {
            self.removing.retain(|r| !same_dir(&r.dir, root));
        }
    }
}

#[cfg(test)]
mod tests;
