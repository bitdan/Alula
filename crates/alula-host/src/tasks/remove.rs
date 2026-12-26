//! 移除并行任务的工作树时怎么处理它的快照分支。
//!
//! 分支里有建任务时存下的快照，可能含有用户没提交过的内容，所以不能悄悄删，也不能悄悄留。
//! 走的仍是「移除工作树」的流程，只在两处接进来：检查完由这里弹确认框（多一个「连分支一起
//! 删除」），工作树移除成功后再删分支。普通工作树任务不经过这里。

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use winc_editor::format::Cancel;
use winc_editor::git::{Git, SnapshotBranch, Worktree};
use winc_i18n::t;

use super::{TaskRow, TaskState};
use crate::chat::saved;

mod tree;

pub use tree::*;

/// 等工作树被移除最多等多久：用户在确认框里取消了，就不再看。
const REMOVE_WAIT: Duration = Duration::from_secs(10 * 60);

/// 等着被移除的工作树：会话编号、目录、什么时候开始等的。
#[derive(Debug, Clone)]
pub struct Removing {
    /// 哪段会话。
    pub id: u64,
    /// 正在移除的工作树。
    pub dir: PathBuf,
    /// 什么时候开始等的。
    pub since: Instant,
}

/// 为什么不能移除任务的工作树。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoRemove {
    /// 不在这个仓库的工作树里。
    Elsewhere,
    /// 锁住了。
    Locked,
    /// 是主工作树，或者正开着。
    Main,
    /// 有窗口或终端正开着它，或者窗口正在看里面的会话。
    Open,
    /// 里面还有会话没停下。
    Busy,
}

/// 任务 `row` 的工作树 `root` 能不能移除：`worktrees` 是仓库的各个工作树，主工作树在前，`current` 是正
/// 开着的那个，`sessions` 是各处的会话。返回它是第几个，和要跟着结束的会话（`row` 在前）。
///
/// # Errors
///
/// 不能时返回原因。
pub fn removable(
    row: &TaskRow,
    root: &Path,
    worktrees: &[Worktree],
    current: Option<usize>,
    sessions: &[TaskRow],
) -> Result<(usize, Vec<TaskRow>), NoRemove> {
    let i = movable(root, worktrees, current)?;
    let mut related = vec![row.clone()];
    related.extend(
        sessions
            .iter()
            .filter(|s| s.id != row.id && same_dir(&s.dir, &row.dir))
            .cloned(),
    );
    if related.iter().any(at_work) {
        return Err(NoRemove::Busy);
    }
    Ok((i, related))
}

/// 会话还没停下。
fn at_work(r: &TaskRow) -> bool {
    matches!(
        r.state,
        TaskState::Running | TaskState::Asking | TaskState::Preparing
    )
}

/// 工作树 `root` 本身能不能移除，参数和 [`removable`] 一样。返回它是第几个。
fn movable(root: &Path, worktrees: &[Worktree], current: Option<usize>) -> Result<usize, NoRemove> {
    let worktree = (worktrees.iter()).position(|w| same_dir(&w.path, root));
    let i = worktree.ok_or(NoRemove::Elsewhere)?;
    if worktrees[i].locked {
        return Err(NoRemove::Locked);
    }
    if i == 0 || current == Some(i) {
        return Err(NoRemove::Main);
    }
    Ok(i)
}

/// 会话不要了：结束进程，删掉记录。
pub fn discard(mut session: crate::chat::Session) {
    if session.chat.is_some() {
        session.stop();
    }
    if let Some(id) = session.record_id() {
        crate::chat::forget(session.backend, id);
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
    pub fn take_removed(&mut self) -> Vec<u64> {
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
    pub fn drop_task(&mut self, id: u64) {
        if let Some(at) = self
            .parked
            .iter()
            .position(|s| s.id == id && !s.links.worker.as_ref().is_some_and(|w| w.integrated))
        {
            discard(self.parked.remove(at));
        }
    }
}

/// 工作树已经移除，删掉它的快照分支。
///
/// # Errors
///
/// 分支变了或删不掉时返回原因。
pub fn delete_tree_branch(
    git: &Git,
    root: &Path,
    branch: &SnapshotBranch,
) -> Result<String, String> {
    let name = branch.name();
    match git.delete_snapshot_branch(root, branch, &Cancel::default()) {
        Ok(()) => Ok(t!("git-worktree-branch-deleted", branch = name)),
        Err(e) => Err(t!(
            "git-worktree-branch-delete-failed",
            branch = name,
            error = e
        )),
    }
}
