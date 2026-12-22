//! 移除并行任务的工作树时怎么处理它的快照分支。
//!
//! 分支里有建任务时存下的快照，可能含有用户没提交过的内容，所以不能悄悄删，也不能悄悄留。
//! 走的仍是「移除工作树」的流程，只在两处接进来：检查完由这里弹确认框（多一个「连分支一起
//! 删除」），工作树移除成功后再删分支。普通工作树任务不经过这里。

use std::path::{Path, PathBuf};
use std::sync::mpsc;

use winc_editor::format::Cancel;
use winc_editor::git::{Git, SnapshotBranch, WorktreeCheck};
use winc_i18n::t;

use super::TaskRow;
use crate::app::agent::AgentEvent;
use crate::app::lifecycle::alert::AlertButton;
use crate::app::{App, UserEvent};

/// 移除进行到哪一步。
#[derive(Debug, Default)]
pub(super) struct Removal {
    /// 刚请求移除的工作树和任务记录的分支，等移除前的检查。
    asked: Option<(PathBuf, String)>,
    checking: Option<Checking>,
    /// 用户确认要删的分支，交给紧接着的移除操作。
    delete: Option<SnapshotBranch>,
}

/// 检查完工作树，正在后台查分支。
#[derive(Debug)]
struct Checking {
    root: PathBuf,
    path: PathBuf,
    branch: String,
    check: WorktreeCheck,
    found: mpsc::Receiver<Result<SnapshotBranch, String>>,
}

impl Removal {
    /// 要移除任务 `row` 的工作树了。
    pub(super) fn expect(&mut self, row: &TaskRow) {
        let root = row.worker.as_ref().and_then(|w| w.tree_root());
        self.asked = root.map(Path::to_owned).zip(row.branch.clone());
    }
}

impl App {
    /// 移除工作树 `path` 前的检查做完了。是并行任务的就接过来：查好分支后弹自己的确认框，返回真。
    pub(in crate::app) fn confirm_remove_agent_tree(
        &mut self,
        path: &Path,
        check: WorktreeCheck,
    ) -> bool {
        let asked = self.agent.tasks.removal.asked.take();
        let Some((dir, branch)) = asked.filter(|(dir, _)| winc_editor::same_folder(dir, path))
        else {
            return false;
        };
        let Some(root) = self.git.root.clone() else {
            return false;
        };
        let (sender, found) = mpsc::channel();
        self.agent.tasks.removal.checking = Some(Checking {
            root: root.clone(),
            path: path.to_owned(),
            branch: branch.clone(),
            check,
            found,
        });
        self.spawn_git(UserEvent::Agent(AgentEvent::TreeChecked), move |git| {
            let _ = sender.send(match git {
                Ok(git) => git.snapshot_branch(&root, &dir, &branch, &Cancel::default()),
                Err(e) => Err(crate::app::git::unusable(&e)),
            });
        });
        true
    }

    /// 分支查好了：弹出确认框。
    pub(in crate::app) fn agent_tree_checked(&mut self) {
        let checking = &mut self.agent.tasks.removal.checking;
        let Some(found) = checking.as_ref().and_then(|c| c.found.try_recv().ok()) else {
            return;
        };
        let Some(c) = checking.take() else {
            return;
        };
        // 查的时候换了目录：不再移除。
        if self.git.root.as_ref() != Some(&c.root) {
            return;
        }
        let name = winc_editor::git::repo_name(&c.path);
        let mut detail = t!("git-worktree-remove-confirm-detail").to_owned();
        let mut add = |text: &str| {
            detail.push_str("\n\n");
            detail.push_str(text);
        };
        let (changed, untracked) = (c.check.changed, c.check.untracked);
        let mut files = Vec::new();
        if changed > 0 {
            files.push(t!("git-worktree-modified-files", count = changed));
        }
        if untracked > 0 {
            files.push(t!("git-worktree-untracked-files", count = untracked));
        }
        if !files.is_empty() {
            let files = files.join(t!("git-worktree-files-separator"));
            add(&t!("git-worktree-remove-uncommitted", files = files));
        }
        if c.check.unreachable > 0 {
            let count = c.check.unreachable;
            add(&t!("git-worktree-remove-unreachable", count = count));
        }
        let shown = c.branch.as_str();
        match &found {
            Err(e) => {
                add(&t!(
                    "agent-task-remove-branch-kept",
                    branch = shown,
                    reason = e.as_str()
                ));
            }
            Ok(_) if c.check.merged => add(&t!("agent-task-remove-branch", branch = shown)),
            Ok(_) => add(&t!("agent-task-remove-unmerged", branch = shown)),
        }
        let danger = |title| AlertButton {
            destructive: true,
            ..AlertButton::new(title)
        };
        // 第一个按钮绑 ↩：保留分支。有没提交的改动时「取消」在最前面，没有默认按钮。
        let cancel = AlertButton::cancel(t!("common-cancel"));
        let mut buttons = vec![danger(t!("agent-task-remove-keep-branch"))];
        let branch = found.ok();
        if branch.is_some() {
            buttons.push(danger(t!("agent-task-remove-with-branch")));
        }
        let dirty = changed + untracked + c.check.unreachable > 0;
        buttons.insert(if dirty { 0 } else { buttons.len() }, cancel);
        let first = usize::from(dirty);
        let message = t!("git-worktree-remove-confirm", name = name.as_str());
        let path = c.path;
        let shown = self.present_alert(&message, &detail, buttons, None, move |i, _| {
            let branch = match i.checked_sub(first)? {
                0 => None,
                1 => Some(branch.clone()?),
                _ => return None,
            };
            let event = AgentEvent::RemoveTree(path.clone(), branch);
            Some(UserEvent::Agent(event))
        });
        if !shown {
            self.flash(t!("git-worktree-close-dialog-first"));
        }
    }

    /// 确认了：移除工作树 `path`，成功后再删 `branch`。
    pub(in crate::app::agent) fn remove_agent_tree(
        &mut self,
        path: &Path,
        branch: Option<SnapshotBranch>,
    ) {
        self.agent.tasks.removal.delete = branch;
        self.remove_worktree_now(path, None);
        // 没有开始移除（例如移到废纸篓失败）时不留给下一次。
        self.agent.tasks.removal.delete = None;
    }

    /// 移除工作树后要一起删的快照分支。
    pub(in crate::app) fn take_agent_tree_branch(&mut self) -> Option<SnapshotBranch> {
        self.agent.tasks.removal.delete.take()
    }
}

/// 工作树已经移除，删掉它的快照分支。
pub(in crate::app) fn delete_tree_branch(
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

#[cfg(test)]
mod tests;
