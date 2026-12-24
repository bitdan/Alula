//! 没有窗口时移除任务的工作树，分四步：
//!
//! 1. [`AgentHub::ask_remove`]：会话停着没有，得到 [`RemoveCheck`]；
//! 2. [`RemoveCheck::run`]（后台）：工作树能不能移除、里面有什么会丢，得到 [`RemovePlan`]，由外壳
//!    告诉用户；
//! 3. [`AgentHub::begin_remove`]：用户确认以后再核对一遍会话，结束它们的进程，得到 [`RemoveJob`]；
//! 4. [`RemoveJob::run`]（后台）：再核对一遍工作树，目录移到废纸篓，去掉 Git 的记录，最后按用户
//!    选的删分支。做完交给 [`AgentHub::remove_finished`]。
//!
//! 锁定的、主工作树、外壳正开着的、里面还有会话在做事的一律不动。有没提交的改动或找不回的提交时，
//! 要用户看过现在这份检查结果；看过以后又变了要重新确认。桌面走它自己的「移除工作树」流程，
//! 工作树本身能不能移除的判断和 [`removable`](super::removable) 是同一份。

use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use winc_editor::format::Cancel;
use winc_editor::git::{Git, SnapshotBranch, Worktree, WorktreeCheck};
use winc_i18n::t;

use super::{NoRemove, Removing, at_work, delete_tree_branch, movable, same_dir};
use crate::Tools;
use crate::chat::lead::integrate::inside;
use crate::hub::AgentHub;
use crate::tasks::TaskRow;

/// 移到废纸篓没成时隔多久再试：刚结束的进程可能还占着目录。
const TRASH_RETRIES: [u64; 3] = [150, 350, 700];

/// 把目录移到废纸篓，由外壳给。
pub type Trash<'a> = dyn Fn(&Path) -> io::Result<()> + 'a;

/// 为什么没有移除。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoveError {
    /// 不许移除。
    No(NoRemove),
    /// 有会丢的内容，用户还没看过这份检查结果。
    Unconfirmed(WorktreeCheck),
    /// 这台机器没有废纸篓，会直接删掉，用户还没同意。
    Forever,
    /// 没成，附上原因。
    Failed(String),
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
}

/// 确认过、要在后台做的移除，见 [`RemoveJob::run`]。
#[derive(Debug)]
pub struct RemoveJob {
    plan: RemovePlan,
    consent: RemoveConsent,
}

/// 移除以后有东西找不回来。
fn loses(check: &WorktreeCheck) -> bool {
    check.changed + check.untracked + check.unreachable > 0
}

/// 要丢的内容用户看过没有。
fn agreed(check: &WorktreeCheck, consent: &RemoveConsent) -> Result<(), RemoveError> {
    if loses(check) && consent.seen.as_ref() != Some(check) {
        return Err(RemoveError::Unconfirmed(*check));
    }
    Ok(())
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
        let check = check(&git, &repo, &root, &worktrees)?;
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
}

impl RemoveJob {
    /// 移除工作树，要在后台做。`trash` 把目录移到废纸篓；这台机器没有废纸篓时为 `None`。返回要告诉
    /// 用户的话，可能为空。
    ///
    /// # Errors
    ///
    /// 不许移除、确认以后又变了或没成时返回原因；返回 [`RemoveError::Failed`] 以外的时目录没有动过。
    pub fn run(&self, tools: &Tools, trash: Option<&Trash<'_>>) -> Result<String, RemoveError> {
        let RemovePlan {
            repo, root, branch, ..
        } = &self.plan;
        if trash.is_none() && !self.consent.forever {
            return Err(RemoveError::Forever);
        }
        let git = tools.git().map_err(RemoveError::Failed)?;
        // 确认期间可能锁上了、又改了文件。
        let worktrees = (git.worktrees(repo, &Cancel::default())).map_err(RemoveError::Failed)?;
        movable(root, &worktrees, None).map_err(RemoveError::No)?;
        agreed(&check(&git, repo, root, &worktrees)?, &self.consent)?;
        if let Some(trash) = trash {
            throw_away(root, trash).map_err(|e| {
                let name = winc_editor::git::repo_name(root);
                let error = e.to_string();
                RemoveError::Failed(t!("git-worktree-trash-failed", name = name, error = error))
            })?;
        }
        let target = crate::tools::path_arg(repo, root);
        // 目录已经不在时只删这一个工作树的记录，不用 `prune`。
        let args = ["worktree", "remove", "--force", "--end-of-options", &target];
        git.operate(repo, &args)
            .map_err(|e| RemoveError::Failed(t!("git-worktree-remove-record-failed", error = e)))?;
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
        deleted.map_err(RemoveError::Failed)
    }
}

fn throw_away(root: &Path, trash: &Trash<'_>) -> io::Result<()> {
    let mut done = trash(root);
    for pause in TRASH_RETRIES {
        if done.is_ok() || !winc_backend::fs::is_dir(root) {
            break;
        }
        std::thread::sleep(Duration::from_millis(pause));
        done = trash(root);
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

    /// 要移除停放着的会话 `id` 的工作树：它停着时返回要在后台查的。
    ///
    /// # Errors
    ///
    /// 没有这段会话、它不是工作树任务，或者还没停下时返回原因。
    pub fn ask_remove(&self, id: u64) -> Result<RemoveCheck, NoRemove> {
        let session = self.parked().find(|s| s.id == id);
        let row = session.ok_or(NoRemove::Elsewhere)?.row(None);
        let repo = row.repo.clone().ok_or(NoRemove::Elsewhere)?;
        if row.integrating || row.worker.as_ref().is_some_and(|w| w.cleanup.is_some()) {
            return Err(NoRemove::Busy);
        }
        let tree = row.worker.as_ref().and_then(|w| w.tree_root());
        let root = tree.unwrap_or(&row.dir).to_owned();
        // 不只看这一段：同一个工作树里（包括子目录）别的会话在做事也不行。
        if at_work(&row) || self.rows_inside(&root).iter().any(at_work) {
            return Err(NoRemove::Busy);
        }
        Ok(RemoveCheck { row, repo, root })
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
        self.ask_remove(plan.id).map_err(RemoveError::No)?;
        let root = &plan.root;
        let related = self.rows_inside(root);
        let shown = related.iter().any(|r| r.window.is_some());
        if shown || open.iter().any(|dir| inside(dir, root)) {
            return Err(RemoveError::No(NoRemove::Main));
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
