//! 移除没有并入的任务时，按用户的选择删掉它的快照分支。

use super::*;

/// 确认移除前记下的快照分支。删除时分支还指着这个提交才算没有变过。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnapshotBranch {
    name: String,
    head: String,
}

impl SnapshotBranch {
    /// 分支名，不含 `refs/heads/`。
    pub fn name(&self) -> &str {
        &self.name
    }

    fn full(&self) -> String {
        format!("refs/heads/{}", self.name)
    }
}

impl Git {
    /// 记下快照工作树 `dir` 的分支 `branch` 现在指着哪个提交。
    ///
    /// # Errors
    /// 工作树签出的已经不是这个分支，或者 Git 失败。
    pub fn snapshot_branch(
        &self,
        root: &Path,
        dir: &Path,
        branch: &str,
        cancel: &Cancel,
    ) -> Result<SnapshotBranch, String> {
        let repo = Repo::open(self, root, cancel)?;
        if self.worker_branch(root, dir, cancel)? != branch {
            return Err(t!("git-snapshot-branch-changed").to_owned());
        }
        let mut found = SnapshotBranch {
            name: branch.to_owned(),
            head: String::new(),
        };
        found.head = repo.oid(&["rev-parse", "--verify", &found.full()])?;
        Ok(found)
    }

    /// 工作树移除后删掉快照分支，连同并入时留的备份。
    ///
    /// # Errors
    /// 分支变过、还被别的工作树签出，或者 Git 失败；分支没删成时备份也留着。
    pub fn delete_snapshot_branch(
        &self,
        root: &Path,
        branch: &SnapshotBranch,
        cancel: &Cancel,
    ) -> Result<(), String> {
        let repo = Repo::open(self, root, cancel)?;
        let held = |w: &Worktree| w.branch() == Some(branch.name());
        if self.worktrees(root, cancel)?.iter().any(held) {
            return Err(t!("git-snapshot-branch-held").to_owned());
        }
        let full = branch.full();
        let now = repo.git(&["for-each-ref", "--format=%(refname) %(objectname)", &full])?;
        if now.trim() != format!("{full} {}", branch.head) {
            return Err(t!("git-snapshot-branch-changed").to_owned());
        }
        // 带上原来的提交号：核对之后才变的也不会删掉。
        repo.git(&["update-ref", "-d", &full, &branch.head])?;
        repo.delete_backups(&branch.name)
    }
}
